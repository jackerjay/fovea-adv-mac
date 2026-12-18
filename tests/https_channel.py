"""Exercise the native HTTPS reader with temporary keys or a local signed channel."""
import argparse
import base64
from contextlib import contextmanager
import hashlib
import http.server
import json
from pathlib import Path
import ssl
import subprocess
import sys
import tempfile
import threading
import time

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/'mac'))


def openssl(*args, data=None):
    return subprocess.run(['openssl', *args], input=data, capture_output=True, check=True).stdout


def samples(folder):
    """An independent Mac checkout needs neither a firmware build nor a release key."""
    private = folder/'sample.pem'
    openssl('ecparam', '-name', 'prime256v1', '-genkey', '-noout', '-out', private)
    public = openssl('ec', '-in', private, '-pubout', '-outform', 'der')

    def sign(data):
        return openssl('dgst', '-sha256', '-sign', private, data=data)

    def canonical(data):
        return json.dumps(data, sort_keys=True, separators=(',', ':')).encode()

    for n, channel in enumerate(('tested', 'preview'), 1):
        build = n.to_bytes(4, 'little')
        version = f'0.1.{n}'
        image = bytearray(256 * 1024)
        image[0], image[12], image[23] = 0xe9, 9, 1
        image.extend(bytes([1, 16, 1, 4, 0, 1, n, 0]) + build + public)
        image.extend(hashlib.sha256(image).digest())
        digest = hashlib.sha256(image)
        header = b'FADV8M01' + build + len(image).to_bytes(4, 'little') + digest.digest() + bytes([0, 1, n, 0])
        signature = sign(header)
        package = (header + bytes([len(signature)]) + signature).ljust(128, b'\0') + image
        name = f'Fovea-ADV-{version}.fadv'
        full = folder/f'firmware-v{version}-{n}'/name
        full.parent.mkdir()
        full.write_bytes(package)
        record = dict(board='Cardputer-ADV', layout='default_8MB', schema=1, protocol=1,
                      keyID=hashlib.sha256(public).hexdigest()[:16], version=version, build=n,
                      package=name, channel=channel, size=len(image), sha256=digest.hexdigest(),
                      packageSHA256=hashlib.sha256(package).hexdigest(),
                      licenseSHA256='0'*64, notesSHA256='0'*64, zipSHA256='0'*64, zipSize=1)
        signed = sign(b'Fovea ADV firmware channel v1\0' + canonical(record))
        envelope = dict(signed=record, signature=base64.b64encode(signed).decode())
        (folder/f'{channel}.json').write_bytes(canonical(envelope) + b'\n')
    return public


@contextmanager
def loopback(work, repo):
    if repo is None:
        repo = work
        key = samples(work)
    else:
        from adv_firmware import RELEASE_KEY
        key = RELEASE_KEY
    public = work/'public.der'
    public.write_bytes(key)
    # A fixed response map, never a file server for the project or key directory.
    files = {name: (repo/name).read_bytes() for name in ['tested.json', 'preview.json']}
    for file in repo.glob('firmware-v*/*.fadv'):
        if file.is_file() and not file.is_symlink() and not file.parent.is_symlink():
            files[file.relative_to(repo).as_posix()] = file.read_bytes()
    cert, private, der = work/'tls.crt', work/'tls.pem', work/'tls.der'
    cfg = work/'ssl.cnf'
    cfg.write_text('[req]\ndistinguished_name=dn\nprompt=no\nx509_extensions=ext\n'
                   '[dn]\nCN=127.0.0.1\n[ext]\nsubjectAltName=IP:127.0.0.1\n'
                   'extendedKeyUsage=serverAuth\nbasicConstraints=critical,CA:FALSE\n')
    openssl('req', '-config', cfg, '-newkey', 'rsa:2048', '-nodes', '-x509', '-days', '1',
            '-sha256', '-keyout', private, '-out', cert)
    openssl('x509', '-in', cert, '-outform', 'der', '-out', der)
    requests = []

    class Handler(http.server.BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_GET(self):
            requests.append((self.path, 'Cookie' in self.headers or 'Authorization' in self.headers))
            route, _, name = self.path[1:].partition('/')
            if name not in files or route in ('missing', 'forbidden'):
                return self.send_error(404)
            if route == 'redirect':
                self.send_response(302)
                self.send_header('Location', '/forbidden/' + name)
                self.end_headers()
                return
            data = files[name]
            if route in ('large', 'chunked'):
                data += b' ' * 18000
            if route == 'chunked-package':
                data += b'x'
            if route == 'duplicate':
                data = b'{"signature":"bad",' + data[1:]
            if route == 'modified':
                data = data.replace(b'"zipSize":', b'"zipSize":2')
            if route == 'wrong-track':
                data = files['tested.json']
            if route == 'short':
                data = data[:-1]
            if route == 'tamper':
                data = data[:-1] + bytes([data[-1] ^ 1])
            self.send_response(200)
            self.send_header('Set-Cookie', 'not-for-reuse=1; Secure; Path=/')
            if route == 'encoded':
                self.send_header('Content-Encoding', 'deflate')
            if route.startswith('chunked'):
                self.send_header('Transfer-Encoding', 'chunked')
                data = b'%x\r\n' % len(data) + data + b'\r\n0\r\n\r\n'
            else:
                self.send_header('Content-Length', str(len(data)))
            self.end_headers()
            try:
                for offset in range(0, len(data), 16384):
                    self.wfile.write(data[offset:offset+16384])
                    if route == 'slow':
                        time.sleep(0.03)
            except (OSError, ssl.SSLError):
                pass

    with http.server.ThreadingHTTPServer(('127.0.0.1', 0), Handler) as listener:
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.load_cert_chain(cert, private)
        listener.socket = context.wrap_socket(listener.socket, server_side=True)
        thread = threading.Thread(target=listener.serve_forever, daemon=True)
        thread.start()
        try:
            url = 'https://127.0.0.1:' + str(listener.server_port)
            yield url, public, der, files, requests
        finally:
            listener.shutdown()
            thread.join()
    assert not any(path.startswith('/forbidden/') or auth for path, auth in requests), requests


def check(work, repo, program, app, snapshots, migration, service=None):
    with loopback(work, repo) as (url, public, der, files, requests):
        args = [program, url, public, der]
        if app:
            resources = app.resolve()/'Contents/Resources'
            assert (resources/'release.der').read_bytes() == public.read_bytes()
            tested = json.loads(files['tested.json'])['signed']
            if migration:
                from adv_firmware import VERSION, BUILD
                tested = dict(version=VERSION, build=BUILD)
            track = 'tested' if migration else 'preview'
            directory = snapshots or work
            directory.mkdir(parents=True,exist_ok=True)
            args.extend([resources/'ui', tested['version'], str(tested['build']), directory, track])
        subprocess.run(args, timeout=40, check=True)
    if service:
        assert repo and not app, 'Packaged verification requires a signed channel'
        manifest = subprocess.run([service, '--verify-channel', 'preview'], input=files['preview.json'],
                                   capture_output=True, check=True).stdout
        release = json.loads(manifest)
        current = json.loads(files['tested.json'])['signed']['build']
        raw = (work/'verified.fadv').read_bytes()
        assert raw == files[release['path']]
        verified = subprocess.run([service, '--verify-package', str(current)], input=raw, capture_output=True, check=True)
        assert all(json.loads(verified.stdout)[k]==release[k] for k in ['sha256','version','bytes','build'])
        for opcode, value, payload in [
            ('--verify-package',str(release['build']),raw),
            ('--verify-package',str(current),raw[:-1]+bytes([raw[-1]^1])),
            ('--verify-channel','tested',files['preview.json']),
            ('--verify-channel','preview',files['preview.json'].replace(b'"zipSize":',b'"zipSize":2')),
        ]:
            r=subprocess.run([service,opcode,value],input=payload,capture_output=True)
            assert r.returncode==1 and not r.stdout
        print('PASS signed HTTPS export and packaged Rust verifier',release['version'],release['sha256'])
    if app:
        assert len(requests) == 2 and requests[0][0] == f'/view/{track}.json' and requests[1][0].endswith('.fadv'), requests
        return
    assert len([p for p, _ in requests if p.startswith('/ok/') and p.endswith('.fadv')]) == 1
    assert [p for p, _ in requests if p.startswith('/flow/')] == [
        '/flow/tested.json', '/flow/tested.json', '/flow/preview.json',
        '/flow/' + next(k for k in files if k.endswith('/'+json.loads(files['preview.json'])['signed']['package']))]
    print(f'PASS {len(requests)} loopback GETs, no cookie, credentials or redirect follow')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--releases', type=Path, help='Local firmware release directory with tested < preview')
    parser.add_argument('--app', type=Path, help='Run the packaged WKWebView flow with --releases')
    parser.add_argument('--snapshots', type=Path, help='Save screenshots from the packaged panel test')
    parser.add_argument('--migration', action='store_true', help='Simulate the embedded 0.4.2 receiver without a slot')
    parser.add_argument('--service', type=Path, help='Run a packaged Rust verifier on the signed HTTPS export')
    args = parser.parse_args()
    if args.service and (not args.releases or args.app):
        parser.error('--service requires --releases without --app')
    if args.migration and not args.app:
        parser.error('--migration requires --app')
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        if args.app and not args.releases:
            parser.error('--app requires --releases')
        program = work/'test'
        test = 'UpdatePanelTest.swift' if args.app else 'FirmwareChannelTest.swift'
        subprocess.run(['xcrun', 'swiftc', '-swift-version', '5', '-O', '-parse-as-library',
                        ROOT/'mac/app/UpdatePackage.swift', ROOT/'mac/app/FirmwareChannel.swift',
                        ROOT/'mac/app/UpdateSession.swift', ROOT/'platform/macos/DesktopChannel.swift', ROOT/'platform/macos/Updates.swift', ROOT/'tests/LocalTLS.swift',
                        ROOT/'tests'/test, '-o', program], check=True)
        check(work, args.releases, program, args.app, args.snapshots, args.migration,args.service)
