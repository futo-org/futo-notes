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
        let action: String
        let status: OSStatus
        var description: String {
            let reason = SecCopyErrorMessageString(status, nil).map { $0 as String } ?? "\(status)"
            return "Couldn't \(action) the key in the Keychain: \(reason)"
        }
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

    /// Saves `key`, replacing a saved one in place: the old key stays until the new one is in.
    static func save(_ key: String) throws {
        let data = Data(key.utf8)
        let update: [String: Any] = [
            kSecValueData as String: data,
            kSecAttrAccessible as String: kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
        ]
        let updated = SecItemUpdate(query as CFDictionary, update as CFDictionary)
        if updated == errSecSuccess { return }
        guard updated == errSecItemNotFound else {
            throw Failure(action: "replace", status: updated)
        }
        var add = query
        add[kSecValueData as String] = data
        add[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
        let added = SecItemAdd(add as CFDictionary, nil)
        guard added == errSecSuccess else { throw Failure(action: "save", status: added) }
    }

    /// Deletes the saved key. No key saved counts as cleared; anything else throws, and the
    /// key may still be there.
    static func clear() throws {
        let status = SecItemDelete(query as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound else {
            throw Failure(action: "clear", status: status)
        }
    }
}
