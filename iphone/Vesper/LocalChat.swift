// SPDX-License-Identifier: MPL-2.0

#if COVE_PROOF
import SwiftUI
import UIKit

struct LocalFailure: LocalizedError {
    let errorDescription: String?
    init(_ message: String) { errorDescription = message }
}

@MainActor @Observable
private final class LocalSession {
    let https: Bool
    private(set) var chats: Chats?
    private(set) var notice: String?
    private(set) var pending: CheckedContinuation<Void, Never>?

    init(https: Bool) {
        self.https = https
    }

    func login(_ credentials: Credentials) async throws -> SignIn.Logout {
        let previous = self.chats
        if previous == nil { notice = nil }
        let chats = previous ?? Chats()
        self.chats = chats
        do {
            try await chats.connect(credentials, https: https)
        } catch {
            self.chats = previous
            throw error
        }
        if ProcessInfo.processInfo.environment["COVE_HOLD_LOGIN"] == "1" {
            await withCheckedContinuation { pending = $0 }
        }
        return { exit in
            self.notice = await chats.logout()
            switch exit {
            case .background: break
            case .cancelled: self.chats = previous
            case .signOut: self.chats = nil
            }
        }
    }

    func cancel() {
        if pending == nil { chats?.cancelLogin() }
    }

    func finish() {
        pending?.resume()
        pending = nil
    }
}

@MainActor
private final class BackgroundTime {
    private var id = UIBackgroundTaskIdentifier.invalid

    init(_ operation: Task<Void, Never>) {
        id = UIApplication.shared.beginBackgroundTask(withName: "Leave local region") { [weak self] in
            self?.end()
        }
        Task {
            await operation.value
            end()
        }
    }

    private func end() {
        guard id != .invalid else { return }
        UIApplication.shared.endBackgroundTask(id)
        id = .invalid
    }
}

struct LocalChat: View {
    @Environment(\.scenePhase) private var scenePhase
    @State private var session: LocalSession
    @State private var signIn: SignIn

    init(https: Bool) {
        let session = LocalSession(https: https)
        _session = State(initialValue: session)
        _signIn = State(initialValue: SignIn(
            keychain: Keychain(service: https ? "org.vesper-viewer.local.https" : "org.vesper-viewer.local"),
            login: session.login,
            cancelLogin: session.cancel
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
                    if let notice = session.notice {
                        Text("Previous session · \(notice)").font(.footnote)
                    }
                    if let warning = chats.snapshot?.connection?.warning {
                        Text(warning).font(.footnote)
                    }
                    ChatHome(chats: chats, region: chats.snapshot?.connection?.region, send: chats.send)
                        .task {
                            guard !Task.isCancelled, case .signedIn = signIn.phase else { return }
                            chats.startInbox()
                            while !Task.isCancelled && chats.snapshot?.connection?.closed == false {
                                await chats.poll()
                            }
                        }
                }
            case .starting:
                ProgressView("Connecting…")
            case .goingOffline:
                ProgressView("Going offline…")
            case .signingOut:
                ProgressView("Signing out…")
            default:
                if case .connecting = signIn.phase, let chats = session.chats, chats.needsCode {
                    VerificationCode(chats: chats, signIn: signIn)
                } else {
                    Welcome(signIn: signIn, heading: "Local simulator · Test accounts only")
                }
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
        .onChange(of: scenePhase, initial: true) {
            if scenePhase == .background {
                if let cleanup = signIn.background() { _ = BackgroundTime(cleanup) }
                session.finish()
            } else {
                signIn.setActive(scenePhase == .active)
            }
        }
    }
}

private struct VerificationCode: View {
    let chats: Chats
    let signIn: SignIn
    @State private var code = ""
    @FocusState private var focused: Bool
    @Environment(\.scenePhase) private var scenePhase

    private var valid: Bool {
        code.utf8.count == 6 && code.utf8.allSatisfy { (48...57).contains($0) }
    }

    var body: some View {
        ScrollView {
            VStack(spacing: 18) {
                Image(.mark).resizable().scaledToFit().frame(height: 46).accessibilityHidden(true)
                Text("Verify your login").font(.title.bold())
                Text("Enter the six-digit code for your local test account.")
                    .foregroundStyle(Color.coveSecondary)
                    .multilineTextAlignment(.center)
                TextField("Verification code", text: $code)
                    .keyboardType(.numberPad)
                    .textContentType(.oneTimeCode)
                    .autocorrectionDisabled()
                    .focused($focused)
                    .multilineTextAlignment(.center)
                    .font(.title2.monospacedDigit())
                    .frame(height: 56)
                    .background(Color.covePanel, in: RoundedRectangle(cornerRadius: 15))
                    .privacySensitive()
                    .opacity(scenePhase == .active ? 1 : 0)
                Button {
                    chats.verify(code)
                    code = ""
                } label: {
                    Text("Verify").font(.body.weight(.semibold))
                        .frame(maxWidth: .infinity, minHeight: 54)
                        .foregroundStyle(Color.coveBase)
                        .background(Color.coveAccent, in: RoundedRectangle(cornerRadius: 15))
                }
                .buttonStyle(.plain)
                .disabled(!valid)
                .opacity(valid ? 1 : 0.5)
                Button("Cancel") {
                    code = ""
                    signIn.cancel()
                }
                .frame(minHeight: 44)
            }
            .padding(24)
        }
        .onAppear { focused = true }
    }
}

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
