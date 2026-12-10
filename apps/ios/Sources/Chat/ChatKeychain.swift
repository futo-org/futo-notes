import Foundation
import Security

/// The OpenRouter key, one device-only Keychain item (not synced, not the sync-credential store).
enum ChatKeychain {
    #if FUTO_DEBUG_BUILD
        private static let defaultService = "com.futo.notes.dev.chat"
    #else
        private static let defaultService = "com.futo.notes.chat"
    #endif
    private static let account = "openRouterKey"

    struct Failure: Error, CustomStringConvertible {
        let status: OSStatus
        var description: String { "keychain save failed: \(status)" }
    }

    private static var query: [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: AppLaunchConfiguration.keychainService(
                defaultService: defaultService),
            kSecAttrAccount as String: account,
            kSecAttrSynchronizable as String: false,
        ]
    }

    static func key() -> String? {
        var read = query
        read[kSecReturnData as String] = true
        read[kSecMatchLimit as String] = kSecMatchLimitOne
        var item: CFTypeRef?
        guard SecItemCopyMatching(read as CFDictionary, &item) == errSecSuccess,
            let data = item as? Data
        else { return nil }
        return String(data: data, encoding: .utf8)
    }

    static func save(_ key: String) throws {
        clear()
        var add = query
        add[kSecValueData as String] = Data(key.utf8)
        add[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
        let status = SecItemAdd(add as CFDictionary, nil)
        guard status == errSecSuccess else { throw Failure(status: status) }
    }

    static func clear() {
        SecItemDelete(query as CFDictionary)
    }
}
