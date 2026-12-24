// SPDX-License-Identifier: MPL-2.0

#if COVE_PROOF
import SwiftUI

struct SampleSignIn: View {
    @State private var signIn: SignIn
    @State private var sample: Sample

    init(id: String) {
        let sample = Sample()
        _sample = State(initialValue: sample)
        _signIn = State(initialValue: SignIn(
            keychain: Keychain(service: "org.vesper-viewer.proof.\(id)"),
            login: sample.login
        ))
    }

    var body: some View {
        VStack {
            switch signIn.phase {
            case .signedIn(let warning):
                Text("Sample login accepted")
                Text(sample.username)
                if let warning { Text(warning) }
                Button("Sign out", action: signIn.signOut)
                    .buttonStyle(.bordered)
            case .signingOut:
                ProgressView("Signing out…")
            default:
                Welcome(signIn: signIn, heading: "Sample login · Test accounts only")
                if sample.pending != nil {
                    Button("Finish sample login", action: sample.finish)
                }
                if sample.closed { Text("Sample session closed") }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

@MainActor @Observable
private final class Sample {
    private(set) var pending: CheckedContinuation<Void, Never>?
    private(set) var closed = false
    private(set) var username = ""

    func login(_ credentials: Credentials, reconnecting: Bool) async throws -> SignIn.Logout {
        closed = false
        if ProcessInfo.processInfo.environment["SIGN_IN_DELAYED"] == "1" {
            await withCheckedContinuation { pending = $0 }
        }
        guard credentials.password == "red lighthouse" else { throw Rejected() }
        username = credentials.username
        return { _ in self.closed = true }
    }

    func finish() {
        pending?.resume()
        pending = nil
    }

    struct Rejected: LocalizedError {
        var errorDescription: String? { "Sample login rejected." }
    }
}
#endif
