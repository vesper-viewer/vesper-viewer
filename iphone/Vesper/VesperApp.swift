// SPDX-License-Identifier: MPL-2.0

import SwiftUI

@main
struct VesperApp: App {
    #if !COVE_DEVICE
    @State private var signIn = SignIn()
    #endif

    var body: some Scene {
        WindowGroup {
            Group {
                #if COVE_DEVICE
                SessionView(service: .secondLife)
                #elseif COVE_PROOF
                if let scene = ProcessInfo.processInfo.environment["COVE_SAMPLE"] {
                    SampleChats(scene: scene)
                } else if let service = ProcessInfo.processInfo.environment["SIGN_IN_SAMPLE"] {
                    SampleSignIn(id: service)
                } else if ProcessInfo.processInfo.environment["COVE_LOCAL"] == "1" {
                    SessionView(service: .local(https: false))
                } else if ProcessInfo.processInfo.environment["COVE_LOCAL"] == "https" {
                    SessionView(service: .local(https: true))
                } else {
                    Welcome(signIn: signIn)
                }
                #else
                Welcome(signIn: signIn)
                #endif
            }
            .foregroundStyle(.white)
            .tint(.coveAccent)
            .preferredColorScheme(.dark)
            .background(Color.coveBase.ignoresSafeArea())
        }
    }
}

#if COVE_PROOF
private struct SampleChats: View {
    @State private var chats: Chats
    @State private var exchanges = 0
    let scene: String

    init(scene: String) {
        self.scene = scene
        let history = ProcessInfo.processInfo.environment["COVE_SAMPLE_HISTORY"]
        _chats = State(initialValue: history.map { Chats(history: $0, empty: scene == "empty") } ?? Chats(sample: scene))
    }

    var body: some View {
        ChatHome(chats: chats, region: scene == "populated" ? "Starling Bay" : nil, online: scene != "offline") {
            if ProcessInfo.processInfo.environment["COVE_SAMPLE_HISTORY"] != nil {
                let count = exchanges
                exchanges += 1
                Task { await chats.previewExchange(count) }
            } else {
                chats.previewReply()
            }
        }
    }
}
#endif

extension Color {
    static let coveBase = Color(red: 16/255, green: 18/255, blue: 30/255)
    static let covePanel = Color(red: 33/255, green: 37/255, blue: 57/255)
    static let coveAccent = Color(red: 178/255, green: 186/255, blue: 1)
    static let coveSecondary = Color(red: 164/255, green: 174/255, blue: 196/255)
}

struct Welcome: View {
    @Bindable var signIn: SignIn
    var heading = "Log in to Second Life"
    @FocusState private var focus: Field?

    private enum Field { case username, password }

    var body: some View {
        ScrollView {
            VStack(spacing: 0) {
                HStack(spacing: 10) {
                    Image(.mark).resizable().frame(width: 42, height: 42).accessibilityHidden(true)
                    Text("Vesper").font(.system(size: 39, weight: .bold)).tracking(-1.5)
                }
                .padding(.top, 30)
                .padding(.bottom, 197)
                Text(heading)
                    .font(.title3.weight(.semibold))
                    .padding(.bottom, 22)
                VStack(spacing: 12) {
                    field("person") {
                        TextField("Username", text: $signIn.credentials.username, prompt: prompt("Username"))
                            .textContentType(.username)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                            .submitLabel(.next)
                            .focused($focus, equals: .username)
                            .onSubmit { focus = .password }
                    }
                    field("lock") {
                        SecureField("Password", text: $signIn.credentials.password,
                                    prompt: prompt(signIn.usesSavedPassword ? "Saved password" : "Password"))
                            .accessibilityLabel("Password")
                            .textContentType(.password)
                            .submitLabel(.go)
                            .focused($focus, equals: .password)
                            .onSubmit(submit)
                    }
                }
                .disabled(signIn.isConnecting)
                Button(action: submit) {
                    HStack(spacing: 12) {
                        Text("Log in")
                        if signIn.isConnecting {
                            ProgressView().tint(.coveBase)
                        } else {
                            Image(systemName: "arrow.right")
                        }
                    }
                    .font(.body.weight(.semibold))
                    .foregroundStyle(Color.coveBase)
                    .frame(maxWidth: .infinity, minHeight: 54)
                    .background(Color.coveAccent, in: RoundedRectangle(cornerRadius: 15))
                }
                .buttonStyle(.plain)
                .disabled(!signIn.canSubmit)
                .padding(.top, 23)
                if case .connecting = signIn.phase {
                    Button("Cancel", action: signIn.cancel)
                        .frame(minHeight: 44)
                }
                if signIn.canForget {
                    Button("Forget saved login", action: signIn.forget)
                        .frame(minHeight: 44)
                }
                if let notice {
                    Text(notice)
                        .foregroundStyle(Color.coveSecondary).font(.footnote)
                        .padding(.top, 14)
                }
            }
            .padding(.horizontal, 24)
            .padding(.bottom, 24)
        }
        .background(alignment: .top) {
            Image(.coast)
                .resizable().scaledToFill()
                .frame(height: 323).frame(maxWidth: .infinity)
                .clipped()
                .overlay(LinearGradient(stops: [
                    .init(color: .clear, location: 0.68),
                    .init(color: .coveBase, location: 1)
                ], startPoint: .top, endPoint: .bottom))
                .ignoresSafeArea()
        }
        .scrollDismissesKeyboard(.interactively)
        .onAppear(perform: signIn.start)
    }

    private var notice: String? {
        switch signIn.phase {
        #if !COVE_DEVICE
        case .unavailable: "Sign-in is unavailable in this build."
        #endif
        case .cancelling: "Cancelling login…"
        case .failed(let message): message
        default: nil
        }
    }

    private func submit() {
        focus = nil
        signIn.submit()
    }

    private func prompt(_ text: String) -> Text {
        Text(text).foregroundColor(.coveSecondary)
    }

    private func field(_ icon: String, @ViewBuilder input: () -> some View) -> some View {
        HStack(spacing: 12) {
            Image(systemName: icon).frame(width: 20)
                .foregroundStyle(Color.coveSecondary).accessibilityHidden(true)
            input().frame(minHeight: 54)
        }
        .padding(.horizontal, 16)
        .background(Color.covePanel, in: RoundedRectangle(cornerRadius: 15))
    }
}
