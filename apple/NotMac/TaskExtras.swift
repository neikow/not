import NotCore
import SwiftUI

/// A smart list being made (no `id`) or edited.
struct ViewDraft: Identifiable {
    var id: String?
    var title = ""
    var query = ""
}

/// "Tomorrow 9:00 ⟳ · ⏳ Fri · 2/5 · #home" under a task's title, after a pill saying whether it follows a
/// GitHub issue or a PR (in place of that tag).
struct TaskMeta: View {
    let task: TaskItem
    let today: String
    var done = false
    var hiddenTag: String?
    var subtasks: (UInt32, UInt32) = (0, 0)

    var body: some View {
        let pill = task.link.flatMap { $0.tag == hiddenTag ? nil : $0.pill }
        let tags = task.tags.filter { $0 != hiddenTag && (pill == nil || $0 != task.link?.tag) }
        let (total, finished) = subtasks
        if task.start != nil || task.deadline != nil || task.someday || !tags.isEmpty || total > 0 || pill != nil || task.issue != nil {
            HStack(spacing: 4) {
                if let pill {
                    Text(pill)
                        .foregroundStyle(done ? AnyShapeStyle(.tertiary) : AnyShapeStyle(.secondary))
                        .padding(.horizontal, 6)
                        .background(.quaternary, in: .capsule)
                }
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
                if let issue = task.issue { Text(issue.label).foregroundStyle(.tertiary) }
                if total > 0 { Text("\(finished)/\(total)").foregroundStyle(.tertiary) }
                if !tags.isEmpty { Text(tags.map { "#" + $0 }.joined(separator: " ")).foregroundStyle(.tertiary) }
            }
            .font(.caption)
        }
    }
}

/// Makes or edits a smart list by choosing what it shows: tags (any or all of them), one date, and a few
/// switches. The name follows the choices until one is typed. A filter can also be typed, which is
/// how one that the choices can't say opens.
struct ViewEditor: View {
    let model: AppModel
    let draft: ViewDraft
    @State private var title: String
    @State private var query: String
    @State private var typing: Bool
    /// Create was pressed with nothing to show yet: the line under the name says what's missing.
    @State private var missing = false
    @State private var allTags = false
    @State private var allRepos = false
    /// Read once: they change only when the server checks GitHub.
    @State private var repos: [String]
    /// Tasks need all the tags. Kept while fewer than two are picked, when the filter can't say it:
    /// swapping a tag doesn't lose it.
    @State private var needsAll: Bool
    @Environment(\.dismiss) private var dismiss

    init(model: AppModel, draft: ViewDraft) {
        self.model = model
        self.draft = draft
        _title = State(initialValue: draft.title)
        _query = State(initialValue: draft.query)
        let picks = picksFromQuery(query: draft.query)
        _typing = State(initialValue: picks == nil)
        _needsAll = State(initialValue: picks?.allTags ?? false)
        // One picked before that is no longer known comes along.
        let known = model.repos
        let picked = picks?.repo.map { [$0] } ?? []
        _repos = State(initialValue: known + picked.filter { name in !known.contains { same($0, name) } })
    }

    private var blank: Bool { query.trimmingCharacters(in: .whitespaces).isEmpty }
    private var problem: String? { blank ? nil : model.checkQuery(query) }
    private var picks: FilterPicks? { picksFromQuery(query: query) }

    private var suggested: String {
        let name = picks.map { picksTitle(picks: $0) } ?? ""
        return name.isEmpty ? query.trimmingCharacters(in: .whitespaces) : name
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(draft.id == nil ? "New Smart List" : "Edit Smart List").font(.headline)
            TextField("Name", text: $title, prompt: Text(suggested.isEmpty ? "Name" : suggested))
                .onSubmit(save)
            if typing {
                TextField("Filter", text: $query, prompt: Text("#work !1, #home or #errands, week…"))
                    .font(.body.monospaced())
                    .onSubmit(save)
            }
            Text(status)
                .font(.caption)
                .foregroundStyle(missing || problem != nil ? AnyShapeStyle(.red) : AnyShapeStyle(.secondary))
            if typing, !repos.isEmpty {
                // As tall without any: nothing below moves while typing.
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 6) {
                        ForEach(model.completeRepo(query), id: \.name) { repo in
                            chip("@" + repo.name, false) { query = repo.query + " " }
                        }
                    }
                }
                .frame(height: 26)
            }
            if !typing, let picks { groups(picks) }
            HStack {
                // Back to the choices only when they can say what's typed.
                if !typing || picks != nil {
                    Button(typing ? "Pick from choices" : "Type a filter instead") { typing.toggle() }
                        .buttonStyle(.link)
                }
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button(draft.id == nil ? "Create" : "Save", action: save)
                    .keyboardShortcut(.defaultAction)
            }
        }
        .padding(20)
        .frame(width: 480)
        .onChange(of: query) {
            missing = false
            if let picks, picks.tags.count > 1 { needsAll = picks.allTags }
        }
    }

    private var status: String {
        if let problem { return problem }
        if blank {
            if missing { return typing ? "Type a filter first" : "Pick at least one below first" }
            return typing ? "Tasks matching every word show. “or” joins alternatives, “-” leaves out." : "Pick what it shows"
        }
        let count = model.countQuery(query)
        return count == 1 ? "1 task now" : "\(count) tasks now"
    }

    @ViewBuilder private func groups(_ picks: FilterPicks) -> some View {
        // Those picked come along, even far down the list or no longer on any task.
        let names = model.tags.map(\.name)
        let first = allTags || names.count <= 13 ? names : Array(names.prefix(12))
        let shown = first + picks.tags.filter { !first.contains($0) }
        group("Tags", hint: "any of", several: picks.tags.count > 1) {
            ForEach(shown, id: \.self) { tag in
                pick("#" + tag, picks.tags.contains(tag)) { p in
                    if p.tags.contains(tag) { p.tags.removeAll { $0 == tag } } else { p.tags.append(tag) }
                    p.allTags = needsAll
                    p.untagged = false
                }
            }
            if first.count < names.count {
                Button("All \(names.count) tags") { allTags = true }.buttonStyle(.link)
            }
            pick("No tag", picks.untagged) { p in
                p.untagged.toggle()
                p.tags = []
            }
        }
        if !repos.isEmpty {
            let first = allRepos || repos.count <= 13 ? repos : Array(repos.prefix(12))
            let shown = first + repos.dropFirst(first.count).filter { name in picks.repo.map { same($0, name) } ?? false }
            group("Repository", hint: "one") {
                ForEach(shown, id: \.self) { repo in
                    let on = picks.repo.map { same($0, repo) } ?? false
                    pick("@" + repo, on) { $0.repo = on ? nil : repo }
                }
                if first.count < repos.count {
                    Button("All \(repos.count) repositories") { allRepos = true }.buttonStyle(.link)
                }
            }
        }
        group("When", hint: "one") {
            ForEach([("Today", FilterWhen.today), ("This week", .week), ("Overdue", .overdue), ("Upcoming", .upcoming),
                     ("No date", .noDate), ("Someday", .someday)], id: \.0) { label, when in
                pick(label, picks.when == when) { $0.when = $0.when == when ? nil : when }
            }
        }
        group("Only") {
            pick("High priority", picks.highPriority) { $0.highPriority.toggle() }
            pick("Has a deadline", picks.deadline) { $0.deadline.toggle() }
            pick("Repeating", picks.repeating) { $0.repeating.toggle() }
            pick("Completed", picks.done) { $0.done.toggle() }
        }
    }

    /// With `several` tags, the hint gives way to a choice between any and all of them.
    private func group(_ label: String, hint: String? = nil, several: Bool? = nil, @ViewBuilder _ choices: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 5) {
                Text(label).foregroundStyle(.secondary)
                if several == true {
                    Picker("Tasks need", selection: Binding(get: { needsAll }, set: { all in
                        guard var picks else { return }
                        needsAll = all
                        picks.allTags = all
                        query = picksQuery(picks: picks)
                    })) {
                        Text("any of").tag(false)
                        Text("all of").tag(true)
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                    .controlSize(.small)
                    .fixedSize()
                } else if let hint {
                    Text(hint).foregroundStyle(.tertiary)
                }
            }
            // As tall with the choice as without: nothing below moves when it shows.
            .frame(height: several == nil ? nil : 22)
            .font(.callout.weight(.medium))
            Flow(spacing: 6) { choices() }
        }
    }

    private func pick(_ label: String, _ on: Bool, _ change: @escaping (inout FilterPicks) -> Void) -> some View {
        chip(label, on) {
            guard var picks else { return }
            change(&picks)
            query = picksQuery(picks: picks)
        }
    }

    private func chip(_ label: String, _ on: Bool, _ act: @escaping () -> Void) -> some View {
        Button(action: act) {
            Text(label)
                .padding(.horizontal, 10)
                .padding(.vertical, 4)
                .foregroundStyle(on ? AnyShapeStyle(.white) : AnyShapeStyle(.primary))
                .background(on ? AnyShapeStyle(.tint) : AnyShapeStyle(.quaternary), in: .capsule)
                .contentShape(.capsule)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    private func save() {
        guard !blank, problem == nil else {
            missing = true
            return
        }
        let typed = title.trimmingCharacters(in: .whitespaces)
        let name = typed.isEmpty ? suggested : typed
        if let id = draft.id { model.updateList(id, title: name, query: query) } else { model.addList(name, query: query) }
        dismiss()
    }
}

/// GitHub's names are the same whatever their case.
private func same(_ a: String, _ b: String) -> Bool { a.caseInsensitiveCompare(b) == .orderedSame }

/// Lays its views out in lines, like words.
struct Flow: Layout {
    var spacing: CGFloat = 6

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache _: inout ()) -> CGSize {
        let width = proposal.width ?? .infinity
        let spots = place(subviews, width: width)
        let right = zip(spots, subviews).map { $0.x + $1.sizeThatFits(.unspecified).width }.max() ?? 0
        let bottom = zip(spots, subviews).map { $0.y + $1.sizeThatFits(.unspecified).height }.max() ?? 0
        return CGSize(width: width.isFinite ? width : right, height: bottom)
    }

    func placeSubviews(in bounds: CGRect, proposal _: ProposedViewSize, subviews: Subviews, cache _: inout ()) {
        for (spot, view) in zip(place(subviews, width: bounds.width), subviews) {
            view.place(at: CGPoint(x: bounds.minX + spot.x, y: bounds.minY + spot.y), proposal: .unspecified)
        }
    }

    private func place(_ subviews: Subviews, width: CGFloat) -> [CGPoint] {
        var at = CGPoint.zero
        var line: CGFloat = 0
        return subviews.map { view in
            let size = view.sizeThatFits(.unspecified)
            if at.x > 0, at.x + size.width > width {
                at = CGPoint(x: 0, y: at.y + line + spacing)
                line = 0
            }
            defer { at.x += size.width + spacing }
            line = max(line, size.height)
            return at
        }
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
                key("Today", "T", "sun.max") { model.moveToToday([task.id]) }
                key("Tomorrow", "M", "sunrise") { model.snooze([task.id], .tomorrow) }
                key("Weekend", "W", "sofa") { model.snooze([task.id], .weekend) }
                key("Someday", "S", "cloud") { model.setSomeday(task) }
            }
            HStack(spacing: 6) {
                Button { tagDraft = ""; tagging = true } label: { shortcutLabel("Tag…", "G", "number") }
                    .keyboardShortcut("g", modifiers: [])
                if task.link == nil { key("Done", "D", "checkmark") { model.toggle(task) } }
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

/// Opens a GitHub issue from a task: where, and what will be published (ADR 0045).
struct IssueSheet: View {
    let model: AppModel
    let task: TaskItem
    @Environment(\.dismiss) private var dismiss
    @State private var draft: IssueDraft?
    @State private var github: GithubStatus?
    @State private var repoID: Int64?
    @State private var problem: String?
    @State private var sending = false

    private var repo: GithubRepo? { github?.repos.first { $0.id == repoID } }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Create GitHub Issue").font(.headline)
            if let github {
                if github.account == nil {
                    Text("GitHub isn't connected. Connect it on your server's web page, under GitHub.").foregroundStyle(.secondary)
                } else if github.repos.isEmpty {
                    Text("The app isn't installed on any repository yet. Install it on GitHub first.").foregroundStyle(.secondary)
                } else {
                    preview(github.repos)
                }
            } else if problem == nil {
                ProgressView().controlSize(.small)
            }
            if let problem { Text(problem).foregroundStyle(.red).fixedSize(horizontal: false, vertical: true) }
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }.keyboardShortcut(.cancelAction)
                Button("Create Issue") { create() }
                    .keyboardShortcut(.defaultAction)
                    .disabled(repo == nil || draft == nil || sending)
            }
        }
        .padding(20)
        .frame(width: 460)
        .task {
            draft = model.issueDraft(task.id)
            (github, problem) = await model.github()
        }
    }

    @ViewBuilder private func preview(_ repos: [GithubRepo]) -> some View {
        Picker("Repository", selection: $repoID) {
            Text("Choose…").tag(Int64?.none)
            ForEach(repos, id: \.id) { repo in
                Text("\(repo.name) · \(repo.private ? "Private" : "Public")").tag(Int64?.some(repo.id))
            }
        }
        .disabled(sending)
        if let draft {
            GroupBox {
                ScrollView {
                    VStack(alignment: .leading, spacing: 6) {
                        Text(draft.title).fontWeight(.semibold)
                        if !draft.body.isEmpty { Text(draft.body).foregroundStyle(.secondary) }
                    }
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(6)
                }
                .frame(height: 180)
            }
            if draft.pictures > 0 {
                Text(draft.pictures == 1 ? "The picture in the note is left out." : "The pictures in the note are left out.")
                    .font(.caption).foregroundStyle(.secondary)
            }
        }
        Text(audience).font(.caption).foregroundStyle(.secondary)
    }

    private var audience: String {
        switch repo?.private {
        case nil: "Published under your name and assigned to you."
        case true?: "Those with access to the repository can read this."
        case false?: "The repository is public: everyone can read this."
        }
    }

    private func create() {
        guard let repo, let draft else { return }
        sending = true
        problem = nil
        Task {
            problem = await model.openIssue(task.id, in: repo, draft)
            sending = false
            if problem == nil { dismiss() }
        }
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
                                    if task.link != nil {
                                        TaskCheck(model: model, task: task)
                                    } else {
                                        Button { model.toggle(task) } label: { Image(systemName: "checkmark.circle.fill") }
                                            .buttonStyle(.plain)
                                            .foregroundStyle(.tint)
                                            .help("Reopen")
                                    }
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

/// A task's check. One that follows a GitHub issue or review can't be ticked here (ADR 0039): it shows
/// GitHub's mark until that's done there, and clicking it says so, with the way there and the way out.
struct TaskCheck: View {
    let model: AppModel
    let task: TaskItem
    @State private var open = false

    private var done: Bool { task.completedAt != nil }

    var body: some View {
        if let link = task.link {
            Button { open = true } label: {
                Group {
                    if done { Image(systemName: "checkmark.circle.fill").imageScale(.large).foregroundStyle(.tint) } else { GitHubMark() }
                }
                .contentShape(Circle())
            }
            .buttonStyle(.plain)
            .help(link.says)
            .accessibilityLabel("\(link.says): \(task.title)")
            .popover(isPresented: $open, arrowEdge: .bottom) {
                VStack(alignment: .leading, spacing: 8) {
                    Text(link.says).foregroundStyle(.secondary)
                    if let url = URL(string: link.url) {
                        Link(destination: url) { Label(link.name, systemImage: "arrow.up.forward.square") }
                    }
                    Button("Unlink") {
                        open = false
                        model.unlink(task)
                    }
                    .help("Make it a normal task (⌘Z links it again)")
                }
                .padding(14)
            }
        } else {
            Toggle("", isOn: Binding(
                get: { done },
                set: { _ in withAnimation(.snappy) { model.toggle(task) } }
            ))
            .toggleStyle(.check)
            .labelsHidden()
        }
    }
}

/// Drawn as large as the round check it stands in for.
struct GitHubMark: View {
    var body: some View {
        Image("github")
            .resizable()
            .frame(width: 15, height: 15)
            .foregroundStyle(.secondary)
            // An image has no baseline of its own; this lines it up with the title as the check is.
            .alignmentGuide(.firstTextBaseline) { $0[.bottom] - 2 }
    }
}

/// A task's check: round, as on Android and the web (docs/words-and-icons.md). Boxes in a note's text stay square.
struct CheckStyle: ToggleStyle {
    func makeBody(configuration: Configuration) -> some View {
        Button { configuration.isOn.toggle() } label: {
            Image(systemName: configuration.isOn ? "checkmark.circle.fill" : "circle")
                .imageScale(.large)
                .foregroundStyle(configuration.isOn ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
        // VoiceOver still finds a checkbox that is on or off.
        .accessibilityRepresentation {
            Toggle(isOn: configuration.$isOn) { configuration.label }.toggleStyle(.checkbox)
        }
    }
}

extension ToggleStyle where Self == CheckStyle {
    static var check: CheckStyle { CheckStyle() }
}
