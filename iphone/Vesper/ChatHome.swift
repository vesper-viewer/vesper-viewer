// SPDX-License-Identifier: MPL-2.0

import SwiftUI

struct ChatHome: View {
    let chats: Chats
    let region: String?
    let online: Bool
    let send: () -> Void

    @State private var confirmingClear = false

    var body: some View {
        if let snapshot = chats.snapshot {
            let active = snapshot.active
            let nearby = active != nil && active?.peer == nil
            VStack(spacing: 0) {
                HStack(spacing: 8) {
                    if active?.peer != nil {
                        Button(action: chats.close) {
                            Image(systemName: "chevron.left").frame(width: 44, height: 44)
                        }
                        .accessibilityLabel("Back to chats")
                    }
                    Text(active?.peer?.name ?? (nearby ? "Nearby chat" : "Chats"))
                        .font(.title.bold()).tracking(-0.8).accessibilityAddTraits(.isHeader)
                    Spacer()
                    #if COVE_PROOF || COVE_DEVICE
                    if active == nil, snapshot.connection != nil, !snapshot.recent.isEmpty, snapshot.historyWarning == nil {
                        Button("Clear DM history", systemImage: "trash") { confirmingClear = true }
                            .labelStyle(.iconOnly)
                            .foregroundStyle(Color.coveSecondary)
                            .frame(width: 44, height: 44)
                            .alert("Clear DM history?", isPresented: $confirmingClear) {
                                Button("Cancel", role: .cancel) {}
                                Button("Clear history", role: .destructive, action: chats.clearHistory)
                            } message: {
                                Text("Delete all direct messages for this account from this iPhone? This can’t be undone.")
                            }
                    }
                    #endif
                    Image(.mark).resizable().frame(width: 27, height: 27).accessibilityHidden(true)
                }
                .padding(.vertical, 9)
                if let warning = snapshot.historyWarning {
                    Text(warning).font(.footnote).padding(.bottom, 8)
                }
                if nearby, let region {
                    Label(region, systemImage: "mappin.and.ellipse")
                        .font(.footnote).foregroundStyle(Color.coveSecondary)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.bottom, 10)
                }
                if let active {
                    ConversationView(conversation: active, chats: chats, online: online, send: send)
                        .id(active.peer?.id)
                } else {
                    ChatsList(snapshot: snapshot, chats: chats, online: online)
                }
                HStack(spacing: 0) {
                    tab("Chats", "bubble.left", selected: !nearby, action: chats.close)
                    tab("Nearby", "dot.radiowaves.left.and.right", selected: nearby, action: chats.nearby)
                }
                .padding(4)
                .background(Color.covePanel, in: Capsule())
                .padding(.vertical, 5)
            }
            .buttonStyle(.plain)
            .padding(.horizontal, 17)
        } else {
            ContentUnavailableView("Couldn’t load chats", systemImage: "exclamationmark.bubble")
        }
    }

    private func tab(_ title: String, _ icon: String, selected: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Label(title, systemImage: icon)
                .font(.subheadline.weight(.semibold))
                .frame(maxWidth: .infinity, minHeight: 44)
                .foregroundStyle(selected ? Color.coveBase : .coveSecondary)
                .background(selected ? Color.coveAccent : .clear, in: Capsule())
                .contentShape(Capsule())
        }
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}

private struct ChatsList: View {
    let snapshot: Snapshot
    let chats: Chats
    let online: Bool

    var body: some View {
        ScrollView {
            LazyVStack(spacing: 0) {
                heading("Friends", snapshot.connection?.friendsAvailable != false ? "\(snapshot.friends.filter(\.online).count) online" : "")
                if snapshot.connection?.friendsAvailable == false {
                    empty(online ? "Friends unavailable" : "Friends appear once you’re connected")
                } else if snapshot.friends.isEmpty {
                    empty("No friends to show")
                } else {
                    ScrollView(.horizontal) {
                        HStack(spacing: 0) {
                            ForEach(snapshot.friends, id: \.person.id) { friend in
                                Button { chats.open(friend.person) } label: {
                                    VStack(spacing: 6) {
                                        Avatar(chats: chats, person: friend.person, online: friend.online, size: 47)
                                        Text(friend.person.name).font(.footnote).fixedSize()
                                    }
                                    .frame(minWidth: 60)
                                    .padding(.horizontal, 7)
                                }
                                .accessibilityLabel(friend.person.name)
                                .accessibilityValue(friend.online ? "Online" : "Offline")
                                .accessibilityIdentifier("friend-\(friend.person.id)")
                            }
                        }
                        .padding(.vertical, 9)
                    }
                    .scrollIndicators(.hidden)
                }
                heading("Instant messages", "\(snapshot.unread) unread")
                if snapshot.connection?.offlineUnconfirmed == true {
                    empty("Couldn’t confirm the check for offline messages.")
                }
                ForEach(snapshot.recent, id: \.peer.id) { row in
                    if row.peer.id != snapshot.recent.first?.peer.id {
                        Divider().overlay(Color.covePanel)
                    }
                    Button { chats.open(row.peer) } label: {
                        HStack(spacing: 11) {
                            Avatar(
                                chats: chats, person: row.peer, online: presence(row.peer),
                                size: 45, direct: row.direct
                            )
                            VStack(alignment: .leading, spacing: 3) {
                                Text(row.peer.name).font(.callout.weight(.semibold))
                                Text("\(row.last.previewPrefix)\(row.last.renderedText)")
                                    .accessibilityValue(row.last.delivery)
                                    .font(.subheadline).foregroundStyle(Color.coveSecondary)
                            }
                            .lineLimit(1)
                            Spacer(minLength: 0)
                            VStack(alignment: .trailing, spacing: 3) {
                                if row.last.timestamp != 0 {
                                    Text(Date(timeIntervalSince1970: row.last.timestamp), style: .time)
                                        .font(.caption.monospacedDigit()).foregroundStyle(Color.coveSecondary)
                                }
                                if row.unread > 0 {
                                    Text("\(row.unread)").font(.caption.bold()).foregroundStyle(Color.coveBase)
                                        .padding(.horizontal, 5).frame(minWidth: 19, minHeight: 19)
                                        .background(Color.coveAccent, in: Capsule())
                                        .accessibilityLabel("\(row.unread) unread")
                                }
                            }
                            .fixedSize()
                        }
                        .frame(minHeight: 66)
                        .contentShape(Rectangle())
                    }
                    .accessibilityIdentifier("recent-\(row.peer.id)")
                }
                if snapshot.more, snapshot.historyWarning == nil {
                    Button("More conversations", action: chats.moreChats).frame(minHeight: 44)
                }
                if snapshot.recent.isEmpty && snapshot.connection?.offlineUnconfirmed != true && snapshot.historyWarning == nil {
                    empty("No instant messages yet")
                }
            }
        }
    }

    private func presence(_ person: Person) -> Bool? {
        snapshot.friends.first { $0.person.id == person.id }?.online
    }

    private func heading(_ title: String, _ detail: String) -> some View {
        HStack {
            Text(title).font(.callout.weight(.semibold)).accessibilityAddTraits(.isHeader)
            Spacer()
            Text(detail).font(.footnote).foregroundStyle(Color.coveSecondary)
        }
        .padding(.top, 13).padding(.bottom, 5)
    }

    private func empty(_ text: String) -> some View {
        Text(text).font(.subheadline).foregroundStyle(Color.coveSecondary).padding(.vertical, 24)
    }
}

extension Person {
    var paletteIndex: Int {
        id.utf8.reduce(0) { ($0 * 31 + Int($1)) % 5 }
    }
}

private struct Avatar: View {
    let chats: Chats
    let person: Person
    let online: Bool?
    let size: CGFloat
    var direct = false
    @State private var picture: CGImage?
    @State private var visible = false

    private struct Request: Equatable {
        let id: String
        let connected: Bool
    }

    private var request: Request? {
        guard visible, online != nil || direct else { return nil }
        return Request(id: person.id, connected: chats.snapshot?.connection?.region != nil)
    }

    var body: some View {
        let image = picture.map { Image(decorative: $0, scale: 1) } ?? Image("av\(person.paletteIndex)")
        image.resizable().scaledToFill().frame(width: size, height: size).clipShape(Circle())
            .overlay(alignment: .bottomTrailing) {
                if let online {
                    Circle().fill(online ? Color(red: 0.35, green: 0.89, blue: 0.65) : Color.coveBase)
                        .overlay(Circle().strokeBorder(online ? .clear : Color.coveSecondary, lineWidth: 1.5))
                        .frame(width: 11, height: 11)
                        .background(Circle().fill(Color.coveBase).padding(-2))
                }
            }
            .accessibilityHidden(true)
            #if COVE_PROOF || COVE_DEVICE
            .onGeometryChange(for: Bool.self) { geometry in
                guard var viewport = geometry.bounds(of: .scrollView(axis: .vertical)) else { return false }
                if let strip = geometry.bounds(of: .scrollView(axis: .horizontal)) {
                    viewport = viewport.intersection(strip)
                }
                return viewport.intersects(geometry.frame(in: .local))
            } action: { visible = $0 }
            .task(id: request) {
                guard let request else {
                    picture = nil
                    return
                }
                guard let image = await chats.picture(for: request.id), !Task.isCancelled else { return }
                picture = image
            }
            #endif
    }
}
