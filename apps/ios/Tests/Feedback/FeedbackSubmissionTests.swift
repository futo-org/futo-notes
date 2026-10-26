import Testing

@testable import FutoNotesNative

@Suite("FeedbackSubmission")
struct FeedbackSubmissionTests {
    @Test("sends the return email only when the user gave one")
    func emailIsOptional() {
        #expect(FeedbackSubmission.body(message: "hi", images: [])["email"] == nil)
        #expect(
            FeedbackSubmission.body(message: "hi", images: [], email: "sam@example.com")["email"]
                as? String == "sam@example.com")
    }

    @Test("accepts the email shapes the server accepts, and only those")
    func emailPattern() {
        #expect(FeedbackSubmission.isValidEmail("sam@example.com"))
        for email in [
            "sam", "sam@example", "sam @example.com", "a@b@c.d",
            String(repeating: "x", count: 250) + "@b.co",
        ] {
            #expect(FeedbackSubmission.isValidEmail(email) == false, "\(email)")
        }
    }
}
