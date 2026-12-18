import Foundation
import SQLite3

// The device service is the only writer. Text and search queries stay off its observation stream.
struct HistoryReader {
    let url: URL

    init(url: URL = FileManager.default.homeDirectoryForCurrentUser
        .appendingPathComponent("Library/Application Support/com.fovea.adv/Dictation/history.sqlite3")) {
        self.url = url
    }

    static func validID(_ id: String) -> Bool {
        id.utf8.count == 32 && id.allSatisfy { "0123456789abcdef".contains($0) }
    }

    func page(query: String, offset: Int, id: String? = nil) -> [[String: Any]]? {
        guard offset >= 0, query.utf8.count <= 1024, id.map(Self.validID) ?? true else { return nil }
        var db: OpaquePointer?
        defer { sqlite3_close(db) }
        guard sqlite3_open_v2(url.path, &db, SQLITE_OPEN_READONLY | SQLITE_OPEN_NOFOLLOW, nil) == SQLITE_OK
            else { return nil }
        sqlite3_busy_timeout(db, 300)
        let filter = id == nil ? "instr(lower(body),lower(?1)) > 0" : "id=?1"
        let sql = """
            SELECT id,completed,duration,device,mode,locale,body FROM entries
            WHERE source='local' AND \(filter) ORDER BY completed DESC LIMIT 21 OFFSET ?2
            """
        var statement: OpaquePointer?
        defer { sqlite3_finalize(statement) }
        guard sqlite3_prepare_v2(db, sql, -1, &statement, nil) == SQLITE_OK,
              sqlite3_bind_text(statement, 1, id ?? query, -1, unsafeBitCast(-1, to: sqlite3_destructor_type.self)) == SQLITE_OK,
              sqlite3_bind_int64(statement, 2, Int64(offset)) == SQLITE_OK else { return nil }
        var rows = [[String: Any]]()
        func text(_ index: Int32) -> String {
            guard let s = sqlite3_column_text(statement, index) else { return "" }
            return String(cString: s)
        }
        while true {
            switch sqlite3_step(statement) {
            case SQLITE_DONE: return rows
            case SQLITE_ROW:
                guard Self.validID(text(0)) else { return nil }
                let mode = sqlite3_column_type(statement, 4) == SQLITE_NULL ? -1 : Int(sqlite3_column_int(statement, 4))
                rows.append(["id": text(0), "time": sqlite3_column_double(statement, 1),
                             "duration": Int(sqlite3_column_int(statement, 2)), "device": text(3),
                             "mode": mode, "locale": text(5), "text": text(6)])
            default: return nil
            }
        }
    }
}
