import NotCore
import SwiftUI

/// A smart list being made (no `id`) or edited.
struct ViewDraft: Identifiable {
    var id: String?
    var title = ""
    var query = ""
}

/// "Tomorrow 9:00 ⟳ · ⏳ Fri · 2/5 · #home" under a task's title.
struct TaskMeta: View {
    let task: TaskItem
    let today: String
    var done = false
    var hiddenTag: String?
    var subtasks: (UInt32, UInt32) = (0, 0)

    var body: some View {
        let tags = task.tags.filter { $0 != hiddenTag }
        let (total, finished) = subtasks
        if task.start != nil || task.deadline != nil || task.someday || !tags.isEmpty || total > 0 {
            HStack(spacing: 4) {
                if let start = task.start {
                    Text(scheduleLabel(due: start, time: task.time, repeat: nil, today: today) ?? start)
                        .foregroundStyle(done ? AnyShapeStyle(.tertiary) : start == today ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
                    if task.repeat != nil { Image(systemName: "repeat").imageScale(.small).foregroundStyle(.secondary) }
                }
                if task.someday { Text("Someday").foregroundStyle(.tertiary) }
                if let deadline = task.deadline {
                    let style = done ? AnyShapeStyle(.tertiary) : deadline < today ? AnyShapeStyle(.red) : deadline == today ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary)
                    Image(systemName: "hourglass").imageScale(.small).foregroundStyle(style)
                    Text(scheduleLabel(due: deadline, time: nil, repeat: nil, today: today) ?? deadline).foregroundStyle(style)
                }
                if total > 0 { Text("\(finished)/\(total)").foregroundStyle(.tertiary) }
                if !tags.isEmpty { Text(tags.map { "#" + $0 }.joined(separator: " ")).foregroundStyle(.tertiary) }
            }
            .font(.caption)
        }
    }
}

/// Makes or edits a smart list: a name and a filter, checked as it's typed.
struct ViewEditor: View {
    let model: AppModel
    let draft: ViewDraft
    @State private var title = ""
    @State private var query = ""
    @Environment(\.dismiss) private var dismiss

    private var problem: String? { query.isEmpty ? nil : model.checkQuery(query) }
    private var ready: Bool { !title.trimmingCharacters(in: .whitespaces).isEmpty && !query.isEmpty && problem == nil }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(draft.id == nil ? "New Smart List" : "Edit Smart List").font(.headline)
            TextField("Name", text: $title, prompt: Text("Work, Errands, This week…"))
            TextField("Filter", text: $query, prompt: Text("#work !1, #home or #errands, week…"))
                .font(.body.monospaced())
                .onSubmit(save)
            Text(problem ?? (query.isEmpty ? "Words match together; “or” joins alternatives; “-” leaves out." : "\(model.countQuery(query)) tasks now"))
                .font(.caption)
                .foregroundStyle(problem == nil ? AnyShapeStyle(.secondary) : AnyShapeStyle(.red))
            ScrollView(.horizontal, showsIndicators: false) {
                HStack {
                    ForEach(model.tags.prefix(10), id: \.name) { tag in
                        Button("#" + tag.name) { add("#" + tag.name) }
                    }
                    ForEach([("Today", "today"), ("This week", "week"), ("Overdue", "overdue"), ("Deadline", "deadline"),
                             ("High", "!1"), ("No date", "nodate"), ("Someday", "someday"), ("Untagged", "untagged"), ("Done", "done"), ("or", "or")], id: \.1) { label, term in
                        Button(label) { add(term) }
                    }
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
            }
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button(draft.id == nil ? "Create" : "Save", action: save)
                    .keyboardShortcut(.defaultAction)
                    .disabled(!ready)
            }
        }
        .padding(20)
        .frame(width: 460)
        .onAppear {
            title = draft.title
            query = draft.query
        }
    }

    private func add(_ term: String) {
        query = (query.trimmingCharacters(in: .whitespaces) + " " + term).trimmingCharacters(in: .whitespaces)
    }

    private func save() {
        guard ready else { return }
        if let id = draft.id { model.updateList(id, title: title, query: query) } else { model.addList(title, query: query) }
        dismiss()
    }
}

/// The Inbox one task at a time: give it a day, a tag, park it, finish it or let it go. Each
/// choice moves on to the next, and single keys do each one; ⌘Z takes a choice back.
struct ProcessInboxSheet: View {
    let model: AppModel
    /// Taken once, so tasks sorted away don't shift what's next.
    @State private var queue: [TaskItem] = []
    @State private var at = 0
    @State private var tagging = false
    @State private var tagDraft = ""
    @FocusState private var tagFieldFocused: Bool
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Text("Process Inbox").font(.headline)
                Spacer()
                Text(at < queue.count ? "\(at + 1) of \(queue.count)" : "Done").foregroundStyle(.secondary).monospacedDigit()
            }
            if let task = queue.indices.contains(at) ? queue[at] : nil {
                VStack(alignment: .leading, spacing: 4) {
                    Text(task.title).font(.title2.weight(.semibold))
                    TaskMeta(task: task, today: model.today)
                    if let line = task.notes.split(separator: "\n").first(where: { !$0.trimmingCharacters(in: .whitespaces).isEmpty }) {
                        Text(line).foregroundStyle(.secondary).lineLimit(3).padding(.top, 4)
                    }
                }
                .frame(maxWidth: .infinity, minHeight: 90, alignment: .topLeading)
                .padding(16)
                .background(.quaternary.opacity(0.5), in: .rect(cornerRadius: 14))
                .id(task.id)
                .transition(.push(from: .trailing))

                if tagging {
                    tagField(task)
                } else {
                    actions(task)
                }
            } else {
                ContentUnavailableView("All sorted", systemImage: "tray", description: Text("Everything in the Inbox has a place now."))
                    .frame(minHeight: 160)
                HStack {
                    Spacer()
                    Button("Close") { dismiss() }.keyboardShortcut(.defaultAction)
                }
            }
        }
        .padding(20)
        .frame(width: 520)
        .animation(.snappy, value: at)
        .onAppear { queue = model.viewTasks(model.inboxID) }
    }

    private func next() {
        tagging = false
        at += 1
    }

    @ViewBuilder private func actions(_ task: TaskItem) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 6) {
                key("Today", "T", "star") { model.moveToToday([task.id]) }
                key("Tomorrow", "M", "sunrise") { model.snooze([task.id], .tomorrow) }
                key("Weekend", "W", "sofa") { model.snooze([task.id], .weekend) }
                key("Someday", "S", "cloud") { model.setSomeday(task) }
            }
            HStack(spacing: 6) {
                Button { tagDraft = ""; tagging = true } label: { shortcutLabel("Tag…", "G", "number") }
                    .keyboardShortcut("g", modifiers: [])
                key("Done", "D", "checkmark") { model.toggle(task) }
                Button(role: .destructive) { model.delete(id: task.id); next() } label: { shortcutLabel("Delete", "⌫", "trash") }
                    .keyboardShortcut(.delete, modifiers: [])
                Spacer()
                Button { next() } label: { shortcutLabel("Skip", "→", "arrow.right") }
                    .keyboardShortcut(.rightArrow, modifiers: [])
                Button("Close") { dismiss() }.keyboardShortcut(.cancelAction)
            }
        }
        .buttonStyle(.bordered)
        .controlSize(.large)
    }

    private func key(_ title: String, _ key: Character, _ symbol: String, _ action: @escaping () -> Void) -> some View {
        Button {
            action()
            next()
        } label: {
            shortcutLabel(title, String(key), symbol)
        }
        .keyboardShortcut(KeyEquivalent(Character(key.lowercased())), modifiers: [])
    }

    private func shortcutLabel(_ title: String, _ key: String, _ symbol: String) -> some View {
        HStack(spacing: 6) {
            Image(systemName: symbol)
            Text(title)
            Text(key).font(.caption.monospaced()).foregroundStyle(.tertiary)
        }
    }

    /// Tags for the task: existing ones to click, or type one (comma or space for several).
    @ViewBuilder private func tagField(_ task: TaskItem) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            TextField("Tags, like “work home”", text: $tagDraft)
                .textFieldStyle(.roundedBorder)
                .focused($tagFieldFocused)
                // On the next turn: the field has to be in the window before it can take focus.
                .task {
                    try? await Task.sleep(for: .milliseconds(50))
                    tagFieldFocused = true
                }
                .onSubmit { saveTags(task) }
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    ForEach(model.tags.map(\.name), id: \.self) { name in
                        Button("#" + name) {
                            tagDraft = (tagDraft.trimmingCharacters(in: .whitespaces) + " " + name).trimmingCharacters(in: .whitespaces)
                            tagFieldFocused = true
                        }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                    }
                }
            }
            HStack {
                Spacer()
                Button("Cancel") { tagging = false }.keyboardShortcut(.cancelAction)
                Button("Tag and Next") { saveTags(task) }.keyboardShortcut(.defaultAction)
            }
        }
    }

    private func saveTags(_ task: TaskItem) {
        let typed = tagDraft.split(whereSeparator: { $0 == " " || $0 == "," }).map { String($0).trimmingCharacters(in: CharacterSet(charactersIn: "#")) }.filter { !$0.isEmpty }
        guard !typed.isEmpty else { tagging = false; return }
        var tags = task.tags
        for tag in typed where !tags.contains(tag) { tags.append(tag) }
        model.setTags(task.id, tags)
        next()
    }
}

/// Everything completed, by day, latest first.
struct LogbookSheet: View {
    let model: AppModel
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let done = model.logbook()
        let days = Dictionary(grouping: done) { task in
            Calendar.current.startOfDay(for: Date(timeIntervalSince1970: Double(task.completedAt ?? 0) / 1000))
        }
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text("Logbook").font(.headline)
                Spacer()
                Button("Done") { dismiss() }.keyboardShortcut(.defaultAction)
            }
            if done.isEmpty {
                ContentUnavailableView("Nothing yet", systemImage: "book.closed", description: Text("Tasks you complete are kept here, by day."))
            } else {
                List {
                    ForEach(days.keys.sorted(by: >), id: \.self) { day in
                        Section(Self.label(day)) {
                            ForEach(days[day] ?? [], id: \.id) { task in
                                HStack {
                                    Button { model.toggle(task) } label: { Image(systemName: "checkmark.circle.fill") }
                                        .buttonStyle(.plain)
                                        .foregroundStyle(.tint)
                                        .help("Reopen")
                                    Text(task.title).strikethrough().foregroundStyle(.secondary)
                                    Spacer()
                                    if !task.tags.isEmpty {
                                        Text(task.tags.map { "#" + $0 }.joined(separator: " ")).font(.caption).foregroundStyle(.tertiary)
                                    }
                                }
                            }
                        }
                    }
                }
                .frame(minHeight: 360)
            }
        }
        .padding(20)
        .frame(width: 480)
    }

    private static func label(_ day: Date) -> String {
        if Calendar.current.isDateInToday(day) { return "Today" }
        if Calendar.current.isDateInYesterday(day) { return "Yesterday" }
        return day.formatted(date: .abbreviated, time: .omitted)
    }
}
