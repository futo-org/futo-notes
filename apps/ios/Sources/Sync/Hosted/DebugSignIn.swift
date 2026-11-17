import Foundation

#if DEBUG
    /// Walks a hosted sign-in the way a browser would, for a test user, with no
    /// browser: Puppet cannot reach into `ASWebAuthenticationSession`.
    ///
    /// Three hops, each a `302` read rather than followed: the API's
    /// `/api/auth/oidc/start` to the provider's `/authorize`, the provider's
    /// no-UI `/test/authorize?sub=` (the mock identity provider in the hosted
    /// test stack) back to the API's callback, and the callback to this app's
    /// redirect — which comes back as a string, the way the auth sheet would
    /// hand it over. Cookies ride along in a private, in-memory jar, because
    /// the API binds the sign-in to the browser that started it.
    ///
    /// **Debug builds only.** Against a real identity provider `/test/authorize`
    /// does not exist, and a release build compiles none of this.
    enum DebugSignIn {
        struct Failure: Error, CustomStringConvertible {
            let description: String
        }

        static func redirect(from start: String, sub: String) async throws -> String {
            let browser = URLSession(
                configuration: .ephemeral, delegate: NoRedirects(), delegateQueue: nil)
            defer { browser.finishTasksAndInvalidate() }
            guard let startURL = URL(string: start) else { throw Failure(description: start) }

            let authorize = try await hop(browser, startURL)
            guard var test = URLComponents(url: authorize, resolvingAgainstBaseURL: true) else {
                throw Failure(description: "not a URL: \(authorize)")
            }
            test.path = "/test/authorize"
            test.queryItems =
                (test.queryItems ?? []) + [
                    URLQueryItem(name: "sub", value: sub),
                    URLQueryItem(name: "email", value: "\(sub)@example.test"),
                    URLQueryItem(name: "name", value: sub),
                ]
            guard let testURL = test.url else { throw Failure(description: "\(test)") }
            let callback = try await hop(browser, testURL)
            return try await hop(browser, callback).absoluteString
        }

        private static func hop(_ browser: URLSession, _ url: URL) async throws -> URL {
            let (body, response) = try await browser.data(from: url)
            guard let http = response as? HTTPURLResponse, http.statusCode == 302,
                let location = http.value(forHTTPHeaderField: "Location"),
                let next = URL(string: location, relativeTo: url)?.absoluteURL
            else {
                let status = (response as? HTTPURLResponse)?.statusCode ?? 0
                throw Failure(
                    description:
                        "\(url.path) answered \(status): \(String(decoding: body, as: UTF8.self))")
            }
            return next
        }

        private final class NoRedirects: NSObject, URLSessionTaskDelegate {
            func urlSession(
                _ session: URLSession, task: URLSessionTask,
                willPerformHTTPRedirection response: HTTPURLResponse,
                newRequest request: URLRequest
            ) async -> URLRequest? { nil }
        }
    }
#endif
