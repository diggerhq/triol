// SPDX-License-Identifier: Apache-2.0
import TirolDataFiles

private struct DataFileError: Error {
    let code: Int32
    init(_ code: Int32 = tirol_data_errno()) { self.code = code }
}

private func localPath(_ url: borrowing URL) throws -> String {
    guard url.isFileURL else { throw DataFileError(ENOTSUP) }
    let absolute = url.absoluteURL
    if let host = absolute.host, !host.isEmpty && host.lowercased() != "localhost" {
        throw DataFileError(ENOTSUP)
    }
    let path = absolute.path
    guard !path.isEmpty, !path.utf8.contains(0) else { throw DataFileError(EINVAL) }
    return path
}

extension Data {
    public typealias ReadingOptions = NSDataReadingOptions
    public typealias WritingOptions = NSDataWritingOptions

    public init(contentsOf url: __shared URL, options: ReadingOptions = []) throws {
        guard options.isEmpty else { throw DataFileError(ENOTSUP) }
        let path = try localPath(url)
        let fd = tirol_data_open(path, 0, 0)
        guard fd >= 0 else { throw DataFileError() }
        defer { _ = close(fd) }

        var bytes = Data()
        var chunk = [UInt8](repeating: 0, count: 65536)
        while true {
            let n = chunk.withUnsafeMutableBytes { read(fd, $0.baseAddress, $0.count) }
            if n == 0 { break }
            if n < 0 {
                let error = DataFileError()
                if error.code == EINTR { continue }
                throw error
            }
            bytes.append(contentsOf: chunk.prefix(n))
        }
        self = bytes
    }

    public func write(to url: URL, options: WritingOptions = []) throws {
        let path = try localPath(url)
        guard options.isEmpty || options == .atomic || options == .withoutOverwriting else {
            throw DataFileError(ENOTSUP)
        }
        if options == .atomic {
            // Same directory guarantees a single-filesystem rename. Never
            // truncate the original or downgrade to a direct write on error.
            let bytes = path.utf8CString
            let end = bytes.lastIndex(of: 47).map { $0 + 1 } ?? 0
            var template = Array(bytes[..<end]) + ".tirol-data-XXXXXX".utf8CString
            let fd = mkstemp(&template)
            guard fd >= 0 else { throw DataFileError() }
            do {
                try writeAndClose(fd)
                guard rename(template, path) == 0 else { throw DataFileError() }
            } catch {
                _ = unlink(template)
                throw error
            }
        } else {
            let fd = tirol_data_open(path, 1, options == .withoutOverwriting ? 1 : 0)
            guard fd >= 0 else { throw DataFileError() }
            try writeAndClose(fd)
        }
    }

    private func writeAndClose(_ fd: Int32) throws {
        do {
            try withUnsafeBytes { (buffer: UnsafeRawBufferPointer) in
                var offset = 0
                while offset < buffer.count {
                    let n = TirolDataFiles.write(fd, buffer.baseAddress! + offset,
                                                Swift.min(buffer.count - offset, 65536))
                    if n < 0 {
                        let error = DataFileError()
                        if error.code == EINTR { continue }
                        throw error
                    }
                    guard n > 0 else { throw DataFileError(EIO) }
                    offset += n
                }
            }
        } catch {
            _ = close(fd)
            throw error
        }
        guard close(fd) == 0 else { throw DataFileError() }
    }
}
