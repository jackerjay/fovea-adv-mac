//! Normal, signed application updates only. No path, URL, script, address,
//! partition table or arbitrary public key can be supplied by a package.
use base64::{engine::general_purpose::STANDARD, Engine};
use p256::{
    ecdsa::{signature::Verifier, Signature, VerifyingKey},
    pkcs8::DecodePublicKey,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const ANCHOR: &[u8] = include_bytes!("release.der");
pub const HEADER: usize = 128;
pub const MAX_IMAGE: usize = 0x330000;
pub const MAX_MANIFEST: usize = 16384;
const CONTEXT: &[u8] = b"Fovea ADV firmware channel v1\0";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Invalid {
    Package,
    Signature,
    Manifest,
    Older,
    Replay,
}

fn check_signature(public: &[u8], message: &[u8], der: &[u8]) -> Result<(), Invalid> {
    let verifier = VerifyingKey::from_public_key_der(public).map_err(|_| Invalid::Signature)?;
    let sig = Signature::from_der(der).map_err(|_| Invalid::Signature)?;
    verifier
        .verify(message, &sig)
        .map_err(|_| Invalid::Signature)
}
fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn is_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn version_string(v: &[u8]) -> String {
    format!("{}.{}.{}", v[0], v[1], v[2])
}
fn canonical_version(s: &str) -> bool {
    let mut numbers = s.split('.');
    for _ in 0..3 {
        let Some(part) = numbers.next() else {
            return false;
        };
        if !part.parse::<u8>().is_ok_and(|n| n.to_string() == part) {
            return false;
        }
    }
    numbers.next().is_none()
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    Tested,
    Preview,
}
impl Channel {
    pub fn label(self) -> &'static str {
        match self {
            Self::Tested => "tested",
            Self::Preview => "preview",
        }
    }
}

// Field declaration order is the canonical, sorted compact JSON wire format.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    signature: String,
    signed: Record,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Record {
    board: String,
    build: u32,
    channel: String,
    #[serde(rename = "keyID")]
    key_id: String,
    layout: String,
    #[serde(rename = "licenseSHA256")]
    license_sha256: String,
    #[serde(rename = "notesSHA256")]
    notes_sha256: String,
    package: String,
    #[serde(rename = "packageSHA256")]
    package_sha256: String,
    protocol: u32,
    schema: u32,
    sha256: String,
    size: usize,
    version: String,
    #[serde(rename = "zipSHA256")]
    zip_sha256: String,
    #[serde(rename = "zipSize")]
    zip_size: usize,
}
// Constructed only after authenticating the entire record.
pub struct Release(Record);
impl Release {
    pub fn verify(bytes: &[u8], channel: Channel) -> Result<Self, Invalid> {
        Self::signed(bytes, channel, ANCHOR)
    }
    fn signed(bytes: &[u8], channel: Channel, public: &[u8]) -> Result<Self, Invalid> {
        if bytes.len() > MAX_MANIFEST {
            return Err(Invalid::Manifest);
        }
        let env: Envelope = serde_json::from_slice(bytes).map_err(|_| Invalid::Manifest)?;
        let mut canonical = serde_json::to_vec(&env).map_err(|_| Invalid::Manifest)?;
        canonical.push(b'\n');
        let r = &env.signed;
        if canonical != bytes
            || r.board != "Cardputer-ADV"
            || r.layout != "default_8MB"
            || r.schema != 1
            || r.protocol != 1
            || r.channel != channel.label()
            || r.key_id != digest(public)[..16]
            || !canonical_version(&r.version)
            || r.package != format!("Fovea-ADV-{}.fadv", r.version)
            || r.build == 0
            || !(257..=MAX_IMAGE).contains(&r.size)
            || !(1..=0x400000).contains(&r.zip_size)
            || ![
                &r.sha256,
                &r.package_sha256,
                &r.notes_sha256,
                &r.license_sha256,
                &r.zip_sha256,
            ]
            .iter()
            .all(|s| is_hash(s))
        {
            return Err(Invalid::Manifest);
        }
        let sig = STANDARD
            .decode(&env.signature)
            .map_err(|_| Invalid::Signature)?;
        if STANDARD.encode(&sig) != env.signature {
            return Err(Invalid::Signature);
        }
        let mut message = CONTEXT.to_vec();
        serde_json::to_writer(&mut message, r).map_err(|_| Invalid::Manifest)?;
        check_signature(public, &message, &sig)?;
        Ok(Self(env.signed))
    }
    pub fn version(&self) -> &str {
        &self.0.version
    }
    pub fn build(&self) -> u32 {
        self.0.build
    }
    pub fn bytes(&self) -> usize {
        self.0.size + HEADER
    }
    pub fn checksum(&self) -> &str {
        &self.0.package_sha256
    }
    pub fn package_path(&self) -> String {
        format!(
            "firmware-v{}-{}/{}",
            self.version(),
            self.build(),
            self.0.package
        )
    }
    pub fn history_key(&self) -> String {
        format!("firmwareRelease.{}.{}", self.0.key_id, self.0.channel)
    }
    pub fn check_prior(&self, prior: u32, checksum: &str) -> Result<(), Invalid> {
        if self.build() < prior || (self.build() == prior && self.checksum() != checksum) {
            Err(Invalid::Replay)
        } else {
            Ok(())
        }
    }
    pub fn verify_package(&self, bytes: Vec<u8>, current: u32) -> Result<Package, Invalid> {
        let pkg = Package::verify(bytes, current)?;
        self.matches(&pkg)?;
        Ok(pkg)
    }
    fn matches(&self, pkg: &Package) -> Result<(), Invalid> {
        if pkg.build() != self.build()
            || pkg.version() != self.version()
            || pkg.raw.len() != self.bytes()
            || pkg.checksum() != self.checksum()
            || digest(pkg.image()) != self.0.sha256
        {
            return Err(Invalid::Package);
        }
        Ok(())
    }
}

// The complete application remains immutable between verification and USB transfer.
pub struct Package {
    raw: Vec<u8>,
    build: u32,
    version: String,
    checksum: String,
}
impl Package {
    pub fn build(&self) -> u32 {
        self.build
    }
    pub fn version(&self) -> &str {
        &self.version
    }
    pub fn checksum(&self) -> &str {
        &self.checksum
    }
    pub fn image(&self) -> &[u8] {
        &self.raw[HEADER..]
    }
    pub fn header(&self) -> &[u8] {
        &self.raw[..HEADER]
    }
    pub fn verify(bytes: Vec<u8>, current: u32) -> Result<Self, Invalid> {
        Self::signed(bytes, current, ANCHOR)
    }
    fn signed(bytes: Vec<u8>, current: u32, public: &[u8]) -> Result<Self, Invalid> {
        if !(HEADER + 257..=HEADER + MAX_IMAGE).contains(&bytes.len()) {
            return Err(Invalid::Package);
        }
        let (header, payload) = bytes.split_at(HEADER);
        let build = u32::from_le_bytes(header[8..12].try_into().unwrap());
        let size = u32::from_le_bytes(header[12..16].try_into().unwrap()) as usize;
        let len = header[52] as usize;
        if &header[..8] != b"FADV8M01"
            || size != payload.len()
            || header[51] != 0
            || !(8..=72).contains(&len)
            || header[53 + len..].iter().any(|&n| n != 0)
            || payload[0] != 0xe9
            || payload[12..14] != [9, 0]
            || payload[23] != 1
        {
            return Err(Invalid::Package);
        }
        check_signature(public, &header[..52], &header[53..53 + len])?;
        if current == 0 || build <= current {
            return Err(Invalid::Older);
        }
        let info = [&[1, 16, 1, 4][..], &header[48..52], &header[8..12]].concat();
        if Sha256::digest(payload)[..] != header[16..48]
            || Sha256::digest(&payload[..size - 32])[..] != payload[size - 32..]
            || !payload.windows(public.len()).any(|v| v == public)
            || !payload.windows(info.len()).any(|v| v == info)
        {
            return Err(Invalid::Package);
        }
        Ok(Self {
            build,
            version: version_string(&header[48..51]),
            checksum: digest(&bytes),
            raw: bytes,
        })
    }
}

#[cfg(test)]
pub(crate) mod fixtures {
    use super::*;
    use p256::ecdsa::{signature::Signer, SigningKey};
    use serde_json::json;
    pub struct Example {
        pub raw: Vec<u8>,
        public: Vec<u8>,
        signer: SigningKey,
        build: u32,
    }
    impl Example {
        pub fn new(build: u32, n: usize) -> Self {
            // Test-only identity. No release private key or firmware checkout.
            let signer = SigningKey::from_slice(&[0x65; 32]).unwrap();
            let mut public = ANCHOR[..26].to_vec();
            public.extend_from_slice(signer.verifying_key().to_encoded_point(false).as_bytes());
            let mut raw = vec![0; HEADER + n];
            let (header, image) = raw.split_at_mut(HEADER);
            header[..8].copy_from_slice(b"FADV8M01");
            header[8..12].copy_from_slice(&build.to_le_bytes());
            header[12..16].copy_from_slice(&(n as u32).to_le_bytes());
            header[48..52].copy_from_slice(&[0, 9, 8, 0]);
            image[0] = 0xe9;
            image[12] = 9;
            image[23] = 1;
            image[64..64 + public.len()].copy_from_slice(&public);
            image[160..168].copy_from_slice(&[1, 16, 1, 4, 0, 9, 8, 0]);
            image[168..172].copy_from_slice(&build.to_le_bytes());
            let hash = Sha256::digest(&image[..n - 32]);
            image[n - 32..].copy_from_slice(&hash);
            header[16..48].copy_from_slice(&Sha256::digest(image));
            let sig: Signature = signer.sign(&header[..52]);
            let der = sig.to_der();
            header[52] = der.as_bytes().len() as u8;
            header[53..53 + der.as_bytes().len()].copy_from_slice(der.as_bytes());
            Self {
                raw,
                public,
                signer,
                build,
            }
        }
        pub fn package(&self) -> Package {
            Package::signed(self.raw.clone(), self.build - 1, &self.public).unwrap()
        }
        fn manifest(&self) -> Vec<u8> {
            let r = Record {
                board: "Cardputer-ADV".into(),
                build: self.build,
                channel: "tested".into(),
                key_id: digest(&self.public)[..16].into(),
                layout: "default_8MB".into(),
                license_sha256: "0".repeat(64),
                notes_sha256: "0".repeat(64),
                package: "Fovea-ADV-0.9.8.fadv".into(),
                package_sha256: digest(&self.raw),
                protocol: 1,
                schema: 1,
                sha256: digest(&self.raw[HEADER..]),
                size: self.raw.len() - HEADER,
                version: "0.9.8".into(),
                zip_sha256: "0".repeat(64),
                zip_size: 1,
            };
            let mut data = CONTEXT.to_vec();
            serde_json::to_writer(&mut data, &r).unwrap();
            let sig: Signature = self.signer.sign(&data);
            let mut envelope = serde_json::to_vec(&Envelope {
                signature: STANDARD.encode(sig.to_der().as_bytes()),
                signed: r,
            })
            .unwrap();
            envelope.push(b'\n');
            envelope
        }
    }

    #[test]
    fn package_anchor_version_size_header_target_body_and_padding() {
        let ex = Example::new(32, 803);
        assert!(matches!(
            Package::verify(ex.raw.clone(), 31),
            Err(Invalid::Signature)
        ));
        for n in [0, 32, 33] {
            assert!(matches!(
                Package::signed(ex.raw.clone(), n, &ex.public),
                Err(Invalid::Older)
            ))
        }
        for i in [
            0,
            8,
            12,
            16,
            48,
            51,
            52,
            53,
            78,
            127,
            128,
            140,
            141,
            151,
            186,
            ex.raw.len() - 1,
        ] {
            let mut corrupt = ex.raw.clone();
            corrupt[i] ^= 1;
            assert!(Package::signed(corrupt, 31, &ex.public).is_err(), "{i}");
        }
        assert!(Package::signed(ex.raw[..384].to_vec(), 31, &ex.public).is_err());
        assert!(Package::signed(vec![0; MAX_IMAGE + HEADER + 1], 31, &ex.public).is_err());
        assert_eq!(ex.package().version(), "0.9.8");
    }
    #[test]
    fn channel_envelope_is_exact_and_pinned_to_package() {
        let ex = Example::new(32, 803);
        let bytes = ex.manifest();
        let verify = |data: &[u8]| Release::signed(data, Channel::Tested, &ex.public);
        let r = verify(&bytes).unwrap();
        assert_eq!(r.package_path(), "firmware-v0.9.8-32/Fovea-ADV-0.9.8.fadv");
        assert_eq!(r.bytes(), ex.raw.len());
        assert_eq!(r.check_prior(32, r.checksum()), Ok(()));
        assert_eq!(r.check_prior(33, r.checksum()), Err(Invalid::Replay));
        assert_eq!(r.check_prior(32, &"0".repeat(64)), Err(Invalid::Replay));
        assert!(r.matches(&ex.package()).is_ok());
        assert!(r.matches(&Example::new(32, 804).package()).is_err());
        assert!(r.matches(&Example::new(33, 803).package()).is_err());
        assert!(Release::verify(&bytes, Channel::Tested).is_err());
        assert!(Release::signed(&bytes, Channel::Preview, &ex.public).is_err());
        assert!(verify(&bytes[..bytes.len() - 1]).is_err());
        assert!(verify(&vec![0; MAX_MANIFEST + 1]).is_err());
        let raw = String::from_utf8(bytes).unwrap();
        for bad in [
            raw.replace("\"build\":32", "\"build\":32,\"build\":32"),
            raw.replace("\"signed\":", "\"unknown\":1,\"signed\":"),
            raw.replace("0.9.8", "0.9.9"),
            raw.replace("0.9.8", "00.9.8"),
            raw.replace("Cardputer-ADV", "other"),
            raw.replace("Fovea-ADV-", "../Fovea-ADV-"),
            raw.replace("\"size\":803", "\"size\":801"),
        ] {
            assert_ne!(bad, raw);
            assert!(verify(bad.as_bytes()).is_err());
        }
        assert_eq!(json!(r.build()), 32);
    }
}
