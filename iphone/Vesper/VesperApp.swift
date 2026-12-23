// SPDX-License-Identifier: MPL-2.0

import SwiftUI

@main
struct VesperApp: App {
    var body: some Scene {
        WindowGroup {
            Group {
                #if COVE_PROOF
                if let scene = ProcessInfo.processInfo.environment["COVE_SAMPLE"] {
                    SampleChats(scene: scene)
                } else {
                    Welcome()
                }
                #else
                Welcome()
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
    let scene: String

    init(scene: String) {
        self.scene = scene
        _chats = State(initialValue: Chats(sample: scene))
    }

    var body: some View {
        ChatHome(chats: chats, region: scene == "populated" ? "Starling Bay" : nil, send: chats.previewReply)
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
    var body: some View {
        ScrollView {
            VStack(spacing: 0) {
                HStack(spacing: 10) {
                    Image(.mark).resizable().frame(width: 42, height: 42).accessibilityHidden(true)
                    Text("Vesper").font(.system(size: 39, weight: .bold)).tracking(-1.5)
                }
                .padding(.top, 30)
                .padding(.bottom, 197)
                Text("Log in to Second Life")
                    .font(.title3.weight(.semibold))
                    .padding(.bottom, 22)
                VStack(spacing: 12) {
                    Label("Username", systemImage: "person")
                    Label("Password", systemImage: "lock")
                }
                .labelStyle(FieldStyle())
                Label("Log in", systemImage: "arrow.right")
                    .labelStyle(LoginStyle())
                    .padding(.top, 23)
                Text("Sign-in is unavailable in this build.")
                    .foregroundStyle(Color.coveSecondary).font(.footnote)
                    .padding(.top, 14)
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
    }
}

private struct FieldStyle: LabelStyle {
    func makeBody(configuration: Configuration) -> some View {
        HStack(spacing: 12) {
            configuration.icon.frame(width: 20)
            configuration.title
        }
        .foregroundStyle(Color.coveSecondary)
        .padding(.horizontal, 16)
        .frame(maxWidth: .infinity, minHeight: 54, alignment: .leading)
        .background(Color.covePanel, in: RoundedRectangle(cornerRadius: 15))
    }
}

private struct LoginStyle: LabelStyle {
    func makeBody(configuration: Configuration) -> some View {
        HStack(spacing: 12) {
            configuration.title
            configuration.icon
        }
        .font(.body.weight(.semibold))
        .foregroundStyle(Color.coveBase)
        .frame(maxWidth: .infinity, minHeight: 54)
        .background(Color.coveAccent, in: RoundedRectangle(cornerRadius: 15))
        .accessibilityAddTraits(.isButton)
        .disabled(true)
    }
}
