// SPDX-License-Identifier: MPL-2.0

import SwiftUI

extension Message {
    var renderedText: Text {
        if let action { return Text(verbatim: action).italic() }
        return Text(verbatim: text)
    }
}

/// Reports the scroll view's own position. SwiftUI's geometry can miss its last move.
private struct ScrollWatch: UIViewRepresentable {
    let made: @MainActor (Probe) -> Void
    let moved: @MainActor (UIScrollView) -> Void

    func makeUIView(context: Context) -> Probe {
        let probe = Probe()
        made(probe)
        return probe
    }

    func updateUIView(_ probe: Probe, context: Context) {
        probe.moved = moved
        probe.report()
    }

    static func dismantleUIView(_ probe: Probe, coordinator: ()) {
        probe.moved = nil
        probe.watches = []
    }

    final class Probe: UIView {
        var moved: (@MainActor (UIScrollView) -> Void)?
        private weak var scroll: UIScrollView?
        fileprivate var watches = [NSKeyValueObservation]()
        private var reporting = false

        override func didMoveToWindow() {
            super.didMoveToWindow()
            var view = superview
            while let next = view, !(next is UIScrollView) { view = next.superview }
            scroll = view as? UIScrollView
            let changed: @Sendable () -> Void = { [weak self] in MainActor.assumeIsolated { self?.report() } }
            watches = scroll.map {
                [$0.observe(\.contentOffset) { _, _ in changed() }, $0.observe(\.contentSize) { _, _ in changed() },
                 $0.observe(\.bounds) { _, _ in changed() }]
            } ?? []
            report()
        }

        /// Report once after each round of changes.
        func report() {
            guard !reporting else { return }
            reporting = true
            DispatchQueue.main.async { [weak self] in
                self?.reporting = false
                if let self, let scroll { moved?(scroll) }
            }
        }
    }
}

struct ConversationView: View {
    let conversation: Conversation
    let chats: Chats
    let online: Bool
    let send: () -> Void
    @State private var selection: Person?
    @State private var place: Place

    @MainActor
    private final class Place {
        /// The list owns it, and its callback owns this place.
        weak var probe: ScrollWatch.Probe?
        /// Where the visible messages sit in the list.
        var rows: [UInt64: CGRect] = [:]
        var following: Bool
        var restoring: Bool
        var layout: Layout?
        var resized = ContinuousClock.now
        var corrections = 0

        init(reading: UInt64?) {
            following = reading == nil
            restoring = reading != nil
        }
    }

    private struct Layout: Equatable {
        let newest: UInt64?
        let height: CGFloat
        let visible: CGRect

        var below: CGFloat { height - visible.maxY }
        var atNewest: Bool { below < 8 }
    }

    init(conversation: Conversation, chats: Chats, online: Bool, send: @escaping () -> Void) {
        self.conversation = conversation
        self.chats = chats
        self.online = online
        self.send = send
        _place = State(initialValue: Place(reading: conversation.reading))
    }

    /// Tell the reader scrolling apart from messages, typing or the keyboard changing the space around them.
    private func moved(_ scroll: UIScrollView, _ proxy: ScrollViewProxy) {
        let newest = conversation.messages.last?.id
        // The list can count a new row as shorter than it is until the next change.
        let bottom = newest.flatMap { place.rows[$0]?.maxY } ?? 0
        let new = Layout(newest: newest, height: max(scroll.contentSize.height, bottom),
                         visible: CGRect(origin: scroll.contentOffset, size: scroll.bounds.size))
        let old = place.layout ?? new
        place.layout = new
        if place.restoring, let line = conversation.reading {
            guard let row = place.rows[line] else { return proxy.scrollTo(line, anchor: .bottom) }
            // SwiftUI can stop a few points short.
            let short = row.maxY - new.visible.maxY
            if abs(short) < 1 || row.maxY < new.visible.height {
                place.restoring = false
            } else {
                scroll.contentOffset.y += short
            }
            return
        }
        let resized = old.newest != new.newest || old.height != new.height || old.visible.height != new.visible.height
        if resized {
            place.resized = .now
            place.corrections = 0
        }
        let dragging = scroll.isTracking || scroll.isDecelerating
        if old.newest == new.newest, old.visible.height == new.visible.height {
            if new.atNewest {
                place.following = true
            } else if new.visible.minY < old.visible.minY, new.below > old.below,
                      // SwiftUI also moves the list, but only while the space around it changes.
                      dragging || .now - place.resized > .milliseconds(300) {
                place.following = false
            }
        }
        if place.following {
            chats.read(to: nil, in: conversation)
            // Never argue with SwiftUI over the same layout for long.
            if !dragging, !new.atNewest, place.corrections < 3 {
                place.corrections += 1
                scroll.contentOffset.y = new.height - new.visible.height
            }
        } else if new.visible.height < old.visible.height, let line = conversation.reading {
            proxy.scrollTo(line, anchor: .bottom)
        } else if dragging || !resized, new.visible != old.visible {
            let distance = { (row: CGRect) in abs(row.maxY - new.visible.maxY) }
            if let line = place.rows.min(by: { distance($0.value) < distance($1.value) })?.key {
                chats.read(to: line, in: conversation)
            }
        }
    }

    var body: some View {
        VStack(spacing: 8) {
            ScrollViewReader { proxy in
                GeometryReader { area in
                    ScrollView {
                        LazyVStack(spacing: 2) {
                            if conversation.earlier, chats.snapshot?.historyWarning == nil {
                                Button("Earlier messages", action: chats.earlier)
                                    .frame(minHeight: 44).padding(.bottom, 16)
                            }
                            ForEach(conversation.messages) { message in
                                Bubble(message: message, nearby: conversation.peer == nil, chats: chats,
                                       online: online, selection: $selection)
                                    .padding(.bottom, 16)
                                    .background {
                                        GeometryReader { row in
                                            Color.clear.onChange(of: row.frame(in: .named("list")), initial: true) {
                                                place.rows[message.id] = $1
                                                place.probe?.report()
                                            }
                                        }
                                    }
                                    .onDisappear { place.rows[message.id] = nil }
                            }
                        }
                        .padding(.top, 16)
                        // SwiftUI can misplace content shorter than the view after a scroll.
                        .frame(minHeight: area.size.height, alignment: .bottom)
                        .background { ScrollWatch(made: { place.probe = $0 }) { moved($0, proxy) } }
                        .coordinateSpace(.named("list"))
                    }
                    .defaultScrollAnchor(.bottom)
                    .onAppear {
                        if let line = conversation.reading { proxy.scrollTo(line, anchor: .bottom) }
                    }
                    .onChange(of: [conversation.reading, conversation.messages.last?.id]) { old, new in
                        // Sending while reading back returns to the newest message.
                        if !place.following, new[0] == nil, old[1] != new[1], let newest = new[1] {
                            place.following = true
                            proxy.scrollTo(newest, anchor: .bottom)
                        }
                    }
                    .onChange(of: conversation.messages.first?.id) { oldest, _ in
                        // Earlier messages load above the ones in view, which stay where they are.
                        guard let oldest else { return }
                        var anchor = UnitPoint.top
                        if let row = place.rows[oldest], let view = place.layout?.visible, view.height != row.height {
                            anchor.y = (row.minY - view.minY) / (view.height - row.height)
                        }
                        proxy.scrollTo(oldest, anchor: anchor)
                    }
                    .scrollDismissesKeyboard(.interactively)
                }
            }
            .overlay {
                if conversation.messages.isEmpty {
                    Text("No messages yet").foregroundStyle(Color.coveSecondary)
                }
            }
            if let error = conversation.error {
                Text(error).font(.footnote)
            }
            if !conversation.typing.isEmpty {
                let names = conversation.typing.map(\.name).formatted()
                Text(conversation.typing.count == 1 ? "\(names) is typing…" : "\(names) are typing…")
                    .font(.footnote).foregroundStyle(Color.coveSecondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            HStack(spacing: 8) {
                let prompt = conversation.peer.map { "Message \($0.shortName)" } ?? "Say something nearby"
                TextField(prompt, text: Binding(get: { conversation.draft }, set: { chats.edit($0, in: conversation) }),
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
                .disabled(!online || conversation.draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
            .overlay(RoundedRectangle(cornerRadius: 24).stroke(.white.opacity(0.2)))
            .padding(.bottom, 5)
        }
        #if COVE_PROOF || COVE_DEVICE
        .sheet(item: $selection, onDismiss: { chats.profile(nil) }) { person in
            AvatarProfile(person: person, chats: chats)
        }
        #endif
    }
}

private struct Bubble: View {
    let message: Message
    let nearby: Bool
    let chats: Chats
    let online: Bool
    @Binding var selection: Person?

    @State private var confirmation: UInt64?

    private var fill: Color {
        if message.sender != nil { return .covePanel }
        if message.source == .pending || message.retry != nil {
            return Color(red: 0.27, green: 0.28, blue: 0.35)
        }
        return Color(red: 81/255, green: 86/255, blue: 182/255)
    }

    #if COVE_PROOF || COVE_DEVICE
    private func retry(_ ticket: UInt64) -> some View {
        Button {
            if message.source == .unconfirmed {
                confirmation = ticket
            } else {
                chats.retry(ticket)
            }
        } label: {
            Label("Retry", systemImage: "arrow.clockwise")
                .font(.footnote.weight(.semibold))
                .foregroundStyle(Color.coveAccent)
                .padding(.horizontal, 8)
                .frame(minHeight: 44)
                .contentShape(Rectangle())
        }
        .disabled(!online)
        .alert("Send again?", isPresented: Binding(
            get: { confirmation != nil },
            set: { if !$0 { confirmation = nil } }
        ), presenting: confirmation) { confirmed in
            Button("Cancel", role: .cancel) {}
            Button("Send again") { chats.retry(confirmed) }
        } message: { _ in
            Text("This message may have arrived. Sending it again could create a duplicate.")
        }
    }
    #endif

    @ViewBuilder
    private func speaker(_ person: Person) -> some View {
        #if COVE_PROOF || COVE_DEVICE
        if message.source == .avatar {
            Menu {
                Button("View Profile") {
                    chats.profile(message)
                    selection = person
                }
                Button("Send IM") { chats.open(person) }
            } label: {
                HStack(spacing: 4) {
                    Text(person.name)
                    Image(systemName: "chevron.down").font(.caption2)
                }
                .padding(.vertical, 5)
                .contentShape(Rectangle())
            }
            .accessibilityLabel(person.name)
            .accessibilityIdentifier("speaker-\(person.id)")
        } else {
            Text(person.name)
        }
        #else
        Text(person.name)
        #endif
    }

    var body: some View {
        let mine = message.sender == nil
        let label = message.action ?? message.text
        HStack(spacing: 0) {
            if mine { Spacer(minLength: 32) }
            VStack(alignment: mine ? .trailing : .leading, spacing: 4) {
                if nearby, let sender = message.sender {
                    speaker(sender)
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(sender.speakerColor)
                        .padding(.leading, 8)
                }
                message.renderedText
                    .font(.callout)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.horizontal, 13)
                    .padding(.vertical, 9)
                    .background(fill,
                                in: UnevenRoundedRectangle(topLeadingRadius: mine ? 18 : 4,
                                                           bottomLeadingRadius: 18,
                                                           bottomTrailingRadius: mine ? 4 : 18,
                                                           topTrailingRadius: 18))
                    .accessibilityLabel(mine ? "You, \(label)" : label)
                    .accessibilityValue(message.delivery)
                #if COVE_PROOF || COVE_DEVICE
                if let ticket = message.retry { retry(ticket) }
                #endif
                if message.source == .object || message.source == .system {
                    Text(message.source == .object ? "Object" : "System")
                        .font(.caption).foregroundStyle(Color.coveSecondary)
                        .padding(.horizontal, 8)
                }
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
