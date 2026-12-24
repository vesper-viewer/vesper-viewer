// SPDX-License-Identifier: MPL-2.0

#if COVE_DEVICE
import CryptoKit
import Foundation

func loginIdentifier(_ vendor: UUID?) throws -> [UInt8] {
    guard let vendor else {
        throw Disconnected(link: .interrupted(
            "This iPhone’s identifier is unavailable. Unlock your iPhone and try again."
        ))
    }
    let input = "org.vesper-viewer.Vesper:id0:v1:" + vendor.uuidString.lowercased()
    return Array(SHA256.hash(data: Data(input.utf8)).prefix(16))
}
#endif
