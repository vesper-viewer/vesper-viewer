// SPDX-License-Identifier: MPL-2.0

import SwiftUI

struct ConversationView: View {
    let conversation: Conversation
    let edit: @MainActor @Sendable (String) -> Void
    let send: () -> Void

    var body: some View {
        VStack(spacing: 8) {
            ScrollView {
                LazyVStack(spacing: 18) {
                    ForEach(conversation.messages) { message in
                        Bubble(message: message, nearby: conversation.peer == nil)
                    }
                }
                .padding(.vertical, 16)
            }
            .defaultScrollAnchor(.bottom)
            .scrollDismissesKeyboard(.interactively)
            .overlay {
                if conversation.messages.isEmpty {
                    Text("No messages yet").foregroundStyle(Color.coveSecondary)
                }
            }
            HStack(spacing: 8) {
                let prompt = conversation.peer.map { "Message \($0.shortName)" } ?? "Say something nearby"
                TextField(prompt, text: Binding(get: { conversation.draft }, set: edit),
                          prompt: Text(prompt).foregroundColor(.coveSecondary), axis: .vertical)
                    .accessibilityIdentifier("composer")
                    .font(.callout)
                    .padding(.leading, 15)
                    .padding(.vertical, 8)
                Button(action: send) {
                    Image(systemName: "arrow.up")
                        .font(.body.bold())
                        .foregroundStyle(Color.coveBase)
                        .frame(width: 35, height: 35)
                        .background(Color.coveAccent, in: Circle())
                        .frame(width: 46, height: 46)
                        .contentShape(Rectangle())
                }
                .accessibilityLabel("Send")
                .disabled(conversation.draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
            .overlay(RoundedRectangle(cornerRadius: 24).stroke(.white.opacity(0.2)))
            .padding(.bottom, 5)
        }
    }
}

private struct Bubble: View {
    let message: Message
    let nearby: Bool

    var body: some View {
        let mine = message.sender == nil
        HStack(spacing: 0) {
            if mine { Spacer(minLength: 32) }
            VStack(alignment: .leading, spacing: 4) {
                if nearby, let sender = message.sender {
                    Text(sender.name)
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(sender.speakerColor)
                        .padding(.leading, 8)
                }
                Text(message.text)
                    .font(.callout)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.horizontal, 13)
                    .padding(.vertical, 9)
                    .background(mine ? Color(red: 81/255, green: 86/255, blue: 182/255) : .covePanel,
                                in: UnevenRoundedRectangle(topLeadingRadius: mine ? 18 : 4,
                                                           bottomLeadingRadius: 18,
                                                           bottomTrailingRadius: mine ? 4 : 18,
                                                           topTrailingRadius: 18))
                    .accessibilityLabel(mine ? "You, \(message.text)" : message.text)
            }
            if !mine { Spacer(minLength: 32) }
        }
    }
}

private extension Person {
    var speakerColor: Color {
        [Color(red: 1, green: 0.69, blue: 0.58),
         Color(red: 0.6, green: 0.8, blue: 1),
         .coveAccent,
         Color(red: 0.52, green: 0.87, blue: 0.81),
         Color(red: 1, green: 0.84, blue: 0.53)][paletteIndex]
    }
}
