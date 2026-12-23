// SPDX-License-Identifier: MPL-2.0

#if COVE_PROOF
import SwiftUI

struct LocalFailure: LocalizedError {
    let errorDescription: String?
    init(_ message: String) { errorDescription = message }
}

@MainActor @Observable
private final class LocalSession {
    private(set) var chats: Chats?
    private(set) var notice: String?
    private(set) var pending: CheckedContinuation<Void, Never>?

    func login(_ credentials: Credentials) async throws -> SignIn.Logout {
        notice = nil
        let chats = Chats()
        try await chats.connect(credentials)
        // Let the walkthrough cancel after the region accepts the avatar.
        if ProcessInfo.processInfo.environment["COVE_HOLD_LOGIN"] == "1" {
            await withCheckedContinuation { pending = $0 }
        }
        self.chats = chats
        return {
            self.notice = await chats.logout()
            self.chats = nil
        }
    }

    func finish() {
        pending?.resume()
        pending = nil
    }
}

struct LocalChat: View {
    @State private var session: LocalSession
    @State private var signIn: SignIn

    init() {
        let session = LocalSession()
        _session = State(initialValue: session)
        _signIn = State(initialValue: SignIn(
            keychain: Keychain(service: "org.vesper-viewer.local"),
            login: session.login
        ))
    }

    var body: some View {
        VStack(spacing: 0) {
            switch signIn.phase {
            case .signedIn(_, let warning):
                if let chats = session.chats {
                    HStack {
                        Text("Local simulator").font(.footnote)
                        Spacer()
                        Button("Sign out", action: signIn.signOut)
                            .frame(minHeight: 44)
                    }
                    .padding(.horizontal, 17)
                    if let warning { Text(warning).font(.footnote) }
                    if let warning = chats.snapshot?.connection?.warning {
                        Text(warning).font(.footnote)
                    }
                    ChatHome(chats: chats, region: chats.snapshot?.connection?.region, send: chats.send)
                        .task {
                            while !Task.isCancelled && chats.snapshot?.connection?.closed == false {
                                await chats.poll()
                            }
                        }
                }
            case .signingOut:
                ProgressView("Signing out…")
            default:
                Welcome(signIn: signIn, heading: "Local simulator · Test accounts only")
                if session.pending != nil {
                    Button("Finish local login", action: session.finish)
                        .frame(minHeight: 44)
                }
                if let notice = session.notice {
                    Text(notice).font(.footnote).padding()
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}
#endif

#if COVE_PROOF
struct AvatarProfile: View {
    let person: Person
    let chats: Chats
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    Text(person.name).font(.title.bold())
                    if let profile = chats.snapshot?.connection?.profile, profile.id == person.id {
                        switch profile.status {
                        case .loading:
                            ProgressView("Loading profile…")
                        case .ready:
                            if let about = profile.about { Text(about).textSelection(.enabled) }
                            if let born = profile.bornOn {
                                Text("Born on \(born)").foregroundStyle(Color.coveSecondary)
                            }
                            if profile.about == nil && profile.bornOn == nil {
                                Text("No profile details yet.").foregroundStyle(Color.coveSecondary)
                            }
                        case .unavailable:
                            Text("Profile unavailable.")
                        }
                    } else {
                        Text("Profile unavailable.")
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(20)
            }
            .background(Color.coveBase)
            .navigationTitle("Profile")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                }
            }
        }
        .presentationDetents([.medium, .large])
    }
}
#endif
