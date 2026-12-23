// SPDX-License-Identifier: MPL-2.0

#if COVE_PROOF || COVE_DEVICE
import Foundation
import ImageIO

actor ThumbnailDecoder {
    static let shared = ThumbnailDecoder()

    func decode(_ data: Data) -> CGImage? {
        guard !Task.isCancelled, (1...2_097_152).contains(data.count),
              let source = CGImageSourceCreateWithData(data as CFData, [kCGImageSourceShouldCache: false] as CFDictionary),
              CGImageSourceGetCount(source) == 1,
              let fields = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
              let width = fields[kCGImagePropertyPixelWidth] as? Int, (1...2048).contains(width),
              let height = fields[kCGImagePropertyPixelHeight] as? Int, (1...2048).contains(height)
        else { return nil }
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: 144,
            kCGImageSourceShouldCacheImmediately: true
        ]
        return CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
    }
}
#endif
