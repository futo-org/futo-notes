import Foundation
import UIKit

enum FeedbackSubmission {
    static let maxMessageLength = 10_000

    // The crashlog server's rule, copied in each shell (drift-registry
    // `feedback-email-pattern`) so Send never meets a 400 for the address.
    private static let emailPattern = /[^\s@]+@[^\s@]+\.[^\s@]+/
    private static let maxEmailLength = 254

    static func isValidEmail(_ email: String) -> Bool {
        // UTF-16 length, as the server counts it.
        email.utf16.count <= maxEmailLength && email.wholeMatch(of: emailPattern) != nil
    }

    private static var feedbackApiUrl: URL { CrashlogEndpoint.url("/api/feedback") }

    struct Failed: LocalizedError {
        let status: Int?
        var errorDescription: String? {
            guard let status else { return "Could not reach the server." }
            return "The server refused it (HTTP \(status))."
        }
    }

    static func body(message: String, images: [Data], email: String? = nil) -> [String: Any] {
        var body: [String: Any] = [
            "message": message,
            "app_version": Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString")
                as? String ?? "0.0.0",
            "platform": "ios",
            "os_version": "iOS \(UIDevice.current.systemVersion)",
            "device_info": DeviceInfo.hardwareModel(),
            "images": images.map { ["data": $0.base64EncodedString()] },
        ]
        if let email { body["email"] = email }
        return body
    }

    static func send(message: String, email: String?, images: [Data]) async throws {
        var request = URLRequest(url: feedbackApiUrl)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = try JSONSerialization.data(
            withJSONObject: body(message: message, images: images, email: email))

        guard let (_, response) = try? await URLSession.shared.data(for: request),
            let http = response as? HTTPURLResponse
        else { throw Failed(status: nil) }

        guard (200..<300).contains(http.statusCode) else {
            throw Failed(status: http.statusCode)
        }
    }
}
