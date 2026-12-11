import Foundation

/// Runs the `musterbook` command line tool. Every write the app makes goes through it, so writes stay
/// atomic and pass the same secret checks as the CLI and the MCP server.
struct CLI: Sendable {
    let executable: URL
    let root: String

    struct Output: Sendable {
        let status: Int32
        let stdout: Data
        let stderr: String
        var text: String { String(decoding: stdout, as: UTF8.self) }
    }

    struct Failure: LocalizedError {
        let message: String
        var errorDescription: String? { message }
    }

    /// Finds the tool: an explicit path from Settings, then PATH, then the usual install and build spots.
    static func locate(preferred: String) -> URL? {
        let fm = FileManager.default
        var candidates: [String] = []
        if !preferred.isEmpty { candidates.append((preferred as NSString).expandingTildeInPath) }
        let path = ProcessInfo.processInfo.environment["PATH"] ?? ""
        candidates += path.split(separator: ":").map { "\($0)/musterbook" }
        candidates += ["/opt/homebrew/bin/musterbook", "/usr/local/bin/musterbook", "~/.cargo/bin/musterbook",
                       "~/Developer/musterbook/target/release/musterbook", "~/Developer/musterbook/target/debug/musterbook"]
            .map { ($0 as NSString).expandingTildeInPath }
        return candidates.first { fm.isExecutableFile(atPath: $0) }.map { URL(fileURLWithPath: $0) }
    }

    func run(_ args: [String], cwd: String? = nil, stdin: String? = nil) async throws -> Output {
        let exe = executable, root = self.root
        return try await withCheckedThrowingContinuation { cont in
            DispatchQueue.global(qos: .userInitiated).async {
                let p = Process()
                p.executableURL = exe
                p.arguments = ["--root", root] + args
                var env = ProcessInfo.processInfo.environment
                env["NO_COLOR"] = "1"
                p.environment = env
                if let cwd { p.currentDirectoryURL = URL(fileURLWithPath: cwd) }
                let out = Pipe(), err = Pipe(), inp = Pipe()
                p.standardOutput = out; p.standardError = err; p.standardInput = inp
                do { try p.run() } catch { cont.resume(throwing: error); return }
                if let stdin { inp.fileHandleForWriting.write(Data(stdin.utf8)) }
                try? inp.fileHandleForWriting.close()
                // Read both pipes before waiting, so a large output can't fill a pipe and stall the tool.
                var outData = Data(), errData = Data()
                let group = DispatchGroup()
                group.enter(); DispatchQueue.global().async { outData = out.fileHandleForReading.readDataToEndOfFile(); group.leave() }
                group.enter(); DispatchQueue.global().async { errData = err.fileHandleForReading.readDataToEndOfFile(); group.leave() }
                group.wait()
                p.waitUntilExit()
                cont.resume(returning: Output(status: p.terminationStatus, stdout: outData, stderr: String(decoding: errData, as: UTF8.self)))
            }
        }
    }

    /// Runs and decodes JSON from stdout; a non-zero exit becomes an error with the tool's message.
    func json<T: Decodable>(_ type: T.Type, _ args: [String], cwd: String? = nil, allowFailure: Bool = false) async throws -> T {
        let o = try await run(args, cwd: cwd)
        if (o.status != 0 && !allowFailure) || o.stdout.isEmpty {
            throw Failure(message: o.stderr.trimmingCharacters(in: .whitespacesAndNewlines).replacingOccurrences(of: "musterbook: ", with: "").nilIfEmpty ?? "musterbook exited with status \(o.status)")
        }
        return try JSONDecoder().decode(T.self, from: o.stdout)
    }
}
