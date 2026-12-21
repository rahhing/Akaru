import AkaruKit
import Foundation
import Security

final class Keychain: PlatformServices {
    private func query(_ id: String) -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: "app.akaru.ios",
            kSecAttrAccount as String: id
        ]
    }

    private func check(_ status: OSStatus) throws {
        switch status {
        case errSecSuccess: break
        case errSecInteractionNotAllowed, errSecNotAvailable: throw PlatformError.Unavailable
        default: throw PlatformError.Rejected
        }
    }

    func readSecret(id: String) throws -> Data? {
        var request = query(id)
        var result: CFTypeRef?

        request[kSecReturnData as String] = true

        let status = SecItemCopyMatching(request as CFDictionary, &result)

        if status == errSecItemNotFound { return nil }
        try check(status)
        guard let data = result as? Data else { throw PlatformError.Rejected }

        return data
    }

    func writeSecret(id: String, value: Data) throws {
        let request = query(id)
        let fields: [String: Any] = [
            kSecValueData as String: value,
            kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        ]
        let status = SecItemUpdate(request as CFDictionary, fields as CFDictionary)

        if status == errSecItemNotFound {
            try check(SecItemAdd(request.merging(fields) { _, value in value } as CFDictionary, nil))
        } else {
            try check(status)
        }
    }

    func deleteSecret(id: String) throws {
        let status = SecItemDelete(query(id) as CFDictionary)

        if status != errSecItemNotFound { try check(status) }
    }
}
