// SPDX-License-Identifier: MPL-2.0

#if COVE_PROOF || COVE_DEVICE
import CryptoKit
import SwiftUI
import UIKit

@MainActor
enum LoginService {
    #if COVE_DEVICE
    case secondLife

    var keychain: Keychain { Keychain(service: "org.vesper-viewer.secondlife") }

    func begin(_ store: OpaquePointer, _ credentials: Credentials) throws -> LoginAttempt {
        let id0 = try loginIdentifier(UIDevice.current.identifierForVendor)
        let device = Data(SHA256.hash(data: Data(id0)))
        return try LoginAttempt(keychain, credentials, device) { grant in
            vesper_login_ios(store, credentials.username, credentials.password, id0, grant)
        }
    }
    #else
    case local(https: Bool)

    var keychain: Keychain {
        switch self {
        case .local(let https):
            Keychain(service: https ? "org.vesper-viewer.local.https" : "org.vesper-viewer.local")
        }
    }

    func begin(_ store: OpaquePointer, _ credentials: Credentials) throws -> LoginAttempt {
        switch self {
        case .local(let https):
            try LoginAttempt(keychain, credentials, Data("simulator".utf8)) { grant in
                vesper_login(store, credentials.username, credentials.password, https, grant)
            }
        }
    }
    #endif
}

struct LoginAttempt {
    let device: Data
    let remember: Bool
    let usedTrust: Bool

    init(_ keychain: Keychain, _ credentials: Credentials, _ device: Data,
         begin: (String) -> Bool) throws {
        self.device = device
        let (remember, trust) = try keychain.options(for: credentials.username, device: device)
        self.remember = remember
        usedTrust = trust != nil
        guard begin(trust?.value ?? "") else {
            throw LoginFailure("Enter a username or first and last name, and a password.")
        }
    }
}

struct LoginFailure: LocalizedError {
    let errorDescription: String?
    init(_ message: String) { errorDescription = message }
}

@MainActor @Observable
private final class ChatSession {
    let service: LoginService
    private(set) var chats: Chats?
    private(set) var notice: String?
    #if COVE_PROOF
    private(set) var pending: CheckedContinuation<Void, Never>?
    #endif

    init(service: LoginService) {
        self.service = service
    }

    func login(_ credentials: Credentials) async throws -> SignIn.Logout {
        let previous = self.chats
        if previous == nil { notice = nil }
        let chats = previous ?? Chats()
        self.chats = chats
        do {
            try await chats.connect(credentials, service: service)
        } catch {
            self.chats = previous
            throw error
        }
        #if COVE_PROOF
        if ProcessInfo.processInfo.environment["COVE_HOLD_LOGIN"] == "1" {
            await withCheckedContinuation { pending = $0 }
        }
        #endif
        return { exit in
            self.notice = chats.snapshot?.connection?.closed == true ? nil : await chats.logout()
            switch exit {
            case .cancelled: self.chats = previous
            case .signOut: self.chats = nil
            }
        }
    }

    func save(_ credentials: Credentials) throws {
        guard let chats else { throw LoginFailure("The session ended.") }
        try chats.save(credentials, in: service.keychain)
    }

    func cancel() {
        #if COVE_PROOF
        if pending != nil { return }
        #endif
        chats?.cancelLogin()
    }

    #if COVE_PROOF
    func finish() {
        pending?.resume()
        pending = nil
    }
    #endif
}

struct SessionView: View {
    @Environment(\.scenePhase) private var scenePhase
    @State private var session: ChatSession
    @State private var signIn: SignIn

    init(service: LoginService) {
        let session = ChatSession(service: service)
        _session = State(initialValue: session)
        _signIn = State(initialValue: SignIn(
            keychain: service.keychain,
            login: session.login,
            saveLogin: session.save,
            cancelLogin: session.cancel
        ))
    }

    var body: some View {
        VStack(spacing: 0) {
            switch signIn.phase {
            case .signedIn(let warning):
                if let chats = session.chats {
                    HStack {
                        #if COVE_PROOF
                        Text("Local simulator").font(.footnote)
                        #else
                        Text("Second Life").font(.footnote)
                        #endif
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
                            if !Task.isCancelled, chats.snapshot?.connection?.canReconnect == true {
                                signIn.connectionLost()
                            }
                        }
                }
            case .starting:
                ProgressView("Connecting…")
                    .onChange(of: scenePhase, initial: true) {
                        if scenePhase == .active { signIn.start() }
                    }
            case .signingOut:
                ProgressView("Signing out…")
            default:
                if case .connecting = signIn.phase, let chats = session.chats, chats.needsCode {
                    VerificationCode(chats: chats, signIn: signIn)
                } else {
                    #if COVE_DEVICE
                    Welcome(signIn: signIn)
                    #else
                    Welcome(signIn: signIn, heading: "Local simulator · Test accounts only")
                    #endif
                }
                #if COVE_PROOF
                if session.pending != nil {
                    Button("Finish local login", action: session.finish)
                        .frame(minHeight: 44)
                }
                #endif
                if let notice = session.notice {
                    Text(notice).font(.footnote).padding()
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

private struct VerificationCode: View {
    let chats: Chats
    let signIn: SignIn
    @State private var code = ""
    @FocusState private var focused: Bool
    @Environment(\.scenePhase) private var scenePhase

    #if COVE_PROOF
    private let instructions = "Enter the six-digit code for your local test account."
    #else
    private let instructions = "Enter your six-digit Second Life verification code."
    #endif

    private var valid: Bool {
        code.utf8.count == 6 && code.utf8.allSatisfy { (48...57).contains($0) }
    }

    var body: some View {
        ScrollView {
            VStack(spacing: 18) {
                Image(.mark).resizable().scaledToFit().frame(height: 46).accessibilityHidden(true)
                Text("Verify your login").font(.title.bold())
                Text(instructions)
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
                Toggle("Remember this device for 30 days", isOn: Bindable(chats).remember)
                    .font(.subheadline)
                    .tint(.coveAccent)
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
