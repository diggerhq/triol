// SPDX-License-Identifier: Apache-2.0
// Append to uti/UTType.swift in the scratch overlay build for private storage access.
@_spi(TirolURL) import Foundation

extension UTType {
    fileprivate init(resourceObject: TirolUTInterop.UTType) { object = resourceObject }
}

extension Foundation.URLResourceValues {
    public var contentType: UTType? {
        guard let object = contentTypeObject as? TirolUTInterop.UTType else { return nil }
        return UTType(resourceObject: object)
    }
}
