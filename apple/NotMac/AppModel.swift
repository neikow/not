import AppKit
import Foundation
import NotCore
import Observation
import UniformTypeIdentifiers
import SystemConfiguration

@MainActor
@Observable
final class AppModel {
    let inboxID = inboxId()
    let todayID = todayViewId()
    let upcomingID = upcomingViewId()
    let somedayID = somedayViewId()
    let allTasksID = allTasksViewId()
    /// Every list in the user's order, hidden ones too. To browse, use `shownLists`.
    private(set) var lists: [TaskView] = []
    private(set) var tags: [TagInfo] = []
    /// The selected view, arranged for display.
    private(set) var outline = Outline(open: [], completed: [])
    /// Open tasks for today, for the Today badge.
    private(set) var dueCount = 0
    /// Typed in the task list's search field; while set, the list shows matches from every list.
    var taskSearch = "" {
        didSet { if oldValue != taskSearch { reloadTasks() } }
    }
    /// What's typed in the search field on Habits or Workouts, which filter what they show.
    var pageSearch = ""
    /// The sheet that orders and hides lists.
    var arrangingLists = false
    var isSearching: Bool { !taskSearch.trimmingCharacters(in: .whitespaces).isEmpty }
    /// The selected task's subtasks.
    private var selectedSubtasks: [TaskItem] = []
    private(set) var syncState: SyncState?
    /// `nil` until this Mac is paired with a server.
    private(set) var syncInfo: SyncInfo?
    private(set) var canUndo = false
    private(set) var canRedo = false
    var errorMessage: String?

    var selection: SidebarItem? {
        didSet {
            guard oldValue != selection else { return }
            // Picking a list leaves search.
            if !taskSearch.isEmpty { taskSearch = "" }
            if !pageSearch.isEmpty { pageSearch = "" }
            selectedTaskID = nil
            editingTaskID = nil
            selectedHabitID = nil
            selectedNoteID = nil
            addingSubtaskTo = nil
            reloadTasks()
            reloadNotes()
        }
    }

    /// The view shown, if the selection is one (`.list` holds any view id, or a `#tag`).
    var selectedListID: String? {
        get {
            switch selection {
            case .today: todayID
            case .upcoming: upcomingID
            case let .list(id): id
            default: nil
            }
        }
        set { selection = newValue.map(SidebarItem.list) }
    }
    /// The tasks selected in the list; ⇧- and ⌘-click add to it.
    var selectedTaskIDs: Set<String> = [] {
        didSet { if oldValue != selectedTaskIDs { loadSelectedTaskList() } }
    }
    /// The one selected task; nil with none or several.
    var selectedTaskID: String? {
        get { selectedTaskIDs.count == 1 ? selectedTaskIDs.first : nil }
        set { selectedTaskIDs = newValue.map { [$0] } ?? [] }
    }
    /// The task whose title is being edited in place.
    var editingTaskID: String?
    /// The task getting a subtask typed in under it, in the list.
    var addingSubtaskTo: String?
    var showsInspector = false
    /// The Inbox, one task at a time (see `ProcessInboxSheet`).
    var processingInbox = false
    var showsLogbook = false
    /// The task a GitHub issue is about to be opened from.
    var issueFrom: TaskItem?
    /// Bumped to move keyboard focus to the add-task field (⌘N).
    private(set) var addFieldFocusRequests = 0

    /// Tasks whose subtasks are hidden in the lists; on this Mac only.
    private(set) var collapsed = Set(UserDefaults.standard.stringArray(forKey: AppModel.collapsedKey) ?? [])
    private static let collapsedKey = "collapsedTasks"

    /// The list shown in the menu bar extra, remembered across launches.
    var panelListID: String = UserDefaults.standard.string(forKey: AppModel.panelListKey) ?? inboxId() {
        didSet {
            UserDefaults.standard.set(panelListID, forKey: Self.panelListKey)
            reloadPanel()
        }
    }
    /// Open tasks of `panelListID`, without completed subtasks.
    private(set) var panelRows: [OutlineRow] = []

    /// Habits as of `today`: Today's list and the badge.
    private(set) var habits: [HabitSummary] = []
    /// The day Habits shows and checks in on: today, or one of the last days being caught up on.
    var habitDay = AppModel.dayString(.now) {
        didSet { if oldValue != habitDay { reloadHabits() } }
    }
    /// Habits as of `habitDay`, for the Habits screen.
    private(set) var shownHabits: [HabitSummary] = []
    var isHabitToday: Bool { habitDay == today }
    /// Ticks every half minute: timed habits can meet their goal between reloads, so live counts
    /// (the badge, "2 of 4 done") are judged against it.
    private(set) var clock = Date()
    /// Bumped when a menu bar timer setting changes (they live in UserDefaults, unobserved).
    private(set) var timedBarVersion = 0

    /// Whether the timed habit menu bar item is in, kept as stored state: a computed `isInserted`
    /// spins SwiftUI. Updated on reloads, the clock and setting changes.
    private(set) var showsTimedBar = false

    func timedBarChanged() {
        timedBarVersion += 1
        updateTimedBar()
    }

    func updateTimedBar() {
        let shows = !menuBarTimed.isEmpty
        if shows != showsTimedBar { showsTimedBar = shows }
    }

    /// Paired, or holding anything: past the first run (every install from before it existed too).
    var isEstablished: Bool {
        syncInfo != nil || lists.contains { $0.openCount > 0 } || noteCount > 0 || !habits.isEmpty || !workouts.isEmpty
    }
    /// When `habits` was computed: timed habits keep counting from there until the next reload.
    private(set) var habitsLoadedAt = Date()
    var selectedHabitID: String?
    /// The user's local date; habits are checked in on it.
    private(set) var today = AppModel.dayString(.now)

    private(set) var folders: [Folder] = []
    /// Notes of the selected folder (or all notes), or search results.
    private(set) var notes: [NoteSummary] = []
    private(set) var noteCount = 0
    /// How All Notes sorts; folders carry their own.
    private(set) var allNotesSort: NoteSort = .edited
    var selectedNoteID: String?
    var noteSearch = "" {
        didSet { if oldValue != noteSearch { reloadNotes() } }
    }
    /// Bumped to move keyboard focus to the note editor.
    private(set) var editorFocusRequests = 0
    /// An image for the open note's editor to put in at the caret (see `MarkdownEditor`).
    private(set) var imageToInsert: (id: String, request: Int)?
    /// Bumped on every store change, so editors redraw images that just arrived.
    private(set) var imageVersion = 0

    /// Latest first.
    private(set) var workouts: [WorkoutSummary] = []
    var selectedWorkoutID: String? {
        didSet { if oldValue != selectedWorkoutID { reloadWorkout() } }
    }
    private(set) var workout: Workout?
    /// Exercise names used so far, most recent first.
    private(set) var exerciseNames: [String] = []
    /// Working sets per muscle since Monday.
    private(set) var weekMuscles: [MuscleSets] = []
    let restTimer = RestTimer()
    /// Calendar events beside tasks in Today and Upcoming (Settings → Calendar).
    let calendar = CalendarOverlay()

    @ObservationIgnored private let store: NotStore
    @ObservationIgnored private var observer: ModelObserver?
    @ObservationIgnored private(set) lazy var reminders = Reminders(model: self)

    private static let panelListKey = "panelList"

    /// The computer name from System Settings, e.g. "Vitaly's MacBook Air".
    static var defaultDeviceName: String {
        (SCDynamicStoreCopyComputerName(nil, nil) as String?) ?? "Mac"
    }

    init() {
        #if DEBUG
        // Never the installed app's database: debug builds are their own app (apple/project.yml).
        var dir = URL.applicationSupportDirectory.appending(path: "dev.lysen.not.dev", directoryHint: .isDirectory)
        // Dev runs: `-dataDir /tmp/not-demo` keeps a separate, unpaired database.
        if let path = UserDefaults.standard.string(forKey: "dataDir") { dir = URL(filePath: path, directoryHint: .isDirectory) }
        #else
        let dir = URL.applicationSupportDirectory.appending(path: "dev.lysen.not", directoryHint: .isDirectory)
        #endif
        do {
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            store = try NotStore(path: dir.appending(path: "not.db").path)
        } catch {
            fatalError("Cannot open the local database in \(dir.path): \(error)")
        }
        let observer = ModelObserver(model: self)
        store.setObserver(observer: observer)
        self.observer = observer
        let store = store
        NoteImageCache.shared.load = { id in (try? store.image(id: id)).flatMap { $0 } }
        selectedListID = inboxID
        // What's been in the trash for 30 days goes for good (every device doing it is harmless).
        _ = try? store.purgeTrash(nowMs: Self.nowMs())
        reload()
        Task { @MainActor [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(30))
                guard let self else { return }
                self.clock = Date()
                self.updateTimedBar()
            }
        }

        let defaults = UserDefaults.standard
        // Before pairing, the shared server token was kept here in plain text.
        defaults.removeObject(forKey: "token")
        defaults.removeObject(forKey: "serverURL")

        syncInfo = run { try store.syncInfo() } ?? nil
        run { try store.startSync() }
        // Dev runs: `-serverURL http://127.0.0.1:8080 -pairingCode XXXXX-XXXXX` pairs on launch.
        if syncInfo == nil,
           let url = defaults.string(forKey: "serverURL"),
           let code = defaults.string(forKey: "pairingCode") {
            Task { await pair(serverURL: url, code: code, deviceName: Self.defaultDeviceName) }
        }
        #if DEBUG
        applyDevArguments(defaults)
        #endif
    }

    #if DEBUG
    /// Dev runs: `-seedDemo YES` fills an empty database with sample data (use with `-dataDir`);
    /// `-show habits|notes` opens that section, selecting the note titled `-note` or the first one.
    private func applyDevArguments(_ defaults: UserDefaults) {
        if defaults.bool(forKey: "seedDemo"), lists.count == 4, outline.open.isEmpty {
            for title in ["Buy oat milk today !2 #groceries", "Call the dentist tomorrow 9am", "Renew passport by fri !1", "Water plants every 2 days #home", "Learn the cello someday", "Draft report #work"] {
                quickAdd(title)
            }
            if let read = addHabit("Read") { toggleHabit(read) }
            _ = addHabit("Stretch")
            _ = addHabit("Water")
            let rule = TimedRule(atMostOff: true, usualOn: true, nudgeMinutes: 30)
            if let wear = run({ try store.createTimedHabit(title: "Wear retainer", minutes: 120, days: everyDay(), rule: rule) }) {
                let now = Self.nowMs()
                run { try store.setHabitState(id: wear, on: true, from: now - 5 * 3_600_000, to: nil, now: now) }
                run { try store.setHabitState(id: wear, on: false, from: now - 25 * 60_000, to: nil, now: now) }
            }
            for body in [
                "Trip to Lisbon\nPastéis de Belém, tram 28\n\n## Days\n1. Alfama\n2. Belém",
                "Pancakes\nFor Sunday breakfast\n- [ ] Flour\n- [x] Eggs\n- [ ] Milk\n\n- butter\n- **maple** syrup",
            ] {
                if let id = run({ try store.createNote(folderId: nil, body: body) }) { _ = id }
            }
            // A checklist made into tasks.
            if let note = run({ try store.createNote(folderId: nil, body: "Errands\nBefore leaving:\n- [ ] Post office\n- [x] Pharmacy\nThat's all") }) {
                let body = noteBody(note)
                if let moved = run({ try store.checklistToTasks(noteId: note, body: body, start: 0, end: UInt32((body as NSString).length), tag: "") }),
                   let tag = moved.tag,
                   let first = run({ try store.viewOutline(view: "#" + tag, today: today) })?.open.first {
                    _ = run { try store.addTask(target: first.task.id, title: "Stamps", today: today) }
                }
                _ = run { try store.createView(title: "Errands", query: "#errands") }
            }
            // A note with a picture (the app icon), to see images drawn in the editor.
            if let tiff = NSImage(named: NSImage.applicationIconName)?.tiffRepresentation,
               let png = NoteImageEncoder.encode(tiff), let id = addImage(png) {
                _ = run { try store.createNote(folderId: nil, body: "Photos\nThe icon:\n\(imageMarkup(id: id))\nafter") }
            }
        }
        switch defaults.string(forKey: "show") {
        case "habits":
            selection = .habits
            // `-daysBack 2` shows the day before yesterday.
            let back = defaults.integer(forKey: "daysBack")
            if back > 0 { stepHabitDay(by: -back) }
            // `-habit <title>` opens that habit's inspector.
            let all = run { try store.habits(date: today, nowMs: Self.nowMs(), utcOffsetMinutes: Self.utcOffsetMinutes()) } ?? []
            if let title = defaults.string(forKey: "habit"), let h = all.first(where: { $0.habit.title == title }) {
                selectedHabitID = h.habit.id
                showsInspector = true
            }
        case "today": selection = .today
        case "tasks":
            // `-list <view id>` shows that list; `-select 3` selects its first three tasks.
            showList(defaults.string(forKey: "list") ?? inboxID)
            selectedTaskIDs = Set(outline.open.prefix(defaults.integer(forKey: "select")).map(\.task.id))
            showsInspector = true
        case "upcoming": selection = .upcoming
        case "inbox":
            selection = .list(inboxID)
            // `-process YES` opens Process Inbox.
            if defaults.bool(forKey: "process") { processingInbox = true }
        case "workouts":
            selection = .workouts
            if workouts.isEmpty {
                _ = importWorkouts(Self.demoWorkoutLog)
                if let bench = searchExercises("Développé couché avec haltères", limit: 1).first {
                    linkExercise("Bench Haltères", to: bench.id)
                }
                reload()
                if let id = workouts.first?.id, let copy = run({ try store.repeatWorkout(fromId: id, date: today) }),
                   let first = run({ try store.workout(id: copy) })?.exercises.first {
                    updateExercise(first.id, name: first.name, sets: "E 18kg x 10\n26kg x 10 x 2\n26kg x 8\nfelt strong")
                }
                reload()
            }
            selectedWorkoutID = workouts.first?.id
        case "notes":
            selection = .notes(nil)
            let title = defaults.string(forKey: "note")
            selectedNoteID = (notes.first { $0.title == title } ?? notes.first)?.id
        default: break
        }
    }

    private static let demoWorkoutLog = """
    30/10
    Tirage vertical (large)
    66kg x 8 x 3
    Straight Arm Pulldown (double)
    24.8kg x (10 x 2 + 8)
    Curl Biceps Haltères
    14kg x 10 x 2

    02/11
    Bench Haltères
    E 18kg x 10
    24kg x 10 x 3
    Shrugs
    24kg x 20
    24kg x 15 x 2
    Abdos
    """
    #endif

    var selectedList: TaskView? { lists.first { $0.id == selectedListID } }
    var isToday: Bool { selection == .today }
    var isUpcoming: Bool { selection == .upcoming }

    /// Whether any of `texts` has what's typed in the Habits or Workouts search field.
    func matchesPageSearch(_ texts: [String]) -> Bool {
        let query = pageSearch.trimmingCharacters(in: .whitespaces)
        return query.isEmpty || texts.contains { $0.localizedStandardContains(query) }
    }

    /// Search results and Upcoming (always by date) have no order of their own.
    var isDateView: Bool { isUpcoming || isSearching }
    var title: String {
        if isSearching { return "Search" }
        if let id = selectedListID, id.hasPrefix("#") { return id }
        return selectedList?.title ?? "not"
    }
    var inbox: TaskView? { lists.first { $0.id == inboxID } }
    /// The lists the user browses.
    var shownLists: [TaskView] { lists.filter { !$0.hidden } }
    /// What to show when the list shown is gone: Inbox, else the first one not hidden, else Inbox all the same.
    var homeListID: String { inbox?.hidden == true ? shownLists.first?.id ?? inboxID : inboxID }

    /// Shows the view `id` (a built-in, a smart list or a `#tag`), with the sidebar's own item.
    func showList(_ id: String) {
        selection = id == todayID ? .today : id == upcomingID ? .upcoming : .list(id)
    }

    /// Steps to the next (or previous) list in the sidebar, round from the last to the first. From
    /// anything else (a tag, a hidden list, Habits, Notes), forward starts at the first, back at the last.
    func stepList(forward: Bool) {
        let ids = shownLists.map(\.id)
        guard let next = AppModel.neighbour(in: ids, of: selectedListID, forward: forward) else { return }
        showList(next)
    }

    /// The id after (or before) `current` in `ids`, wrapping; nil when there's nowhere else to go.
    nonisolated static func neighbour(in ids: [String], of current: String?, forward: Bool) -> String? {
        guard !ids.isEmpty else { return nil }
        guard let current, let at = ids.firstIndex(of: current) else { return forward ? ids.first : ids.last }
        guard ids.count > 1 else { return nil }
        return ids[(at + (forward ? 1 : ids.count - 1)) % ids.count]
    }
    var panelList: TaskView? { lists.first { $0.id == panelListID } }

    var selectedTask: TaskItem? {
        guard let id = selectedTaskID else { return nil }
        return (outline.open + outline.completed).first { $0.task.id == id }?.task
    }

    /// All the selected tasks, in the list's order.
    var selectedTasks: [TaskItem] { tasks(selectedTaskIDs) }

    /// Those of `ids` in the list, in its order.
    func tasks(_ ids: Set<String>) -> [TaskItem] {
        (outline.open + outline.completed).map(\.task).filter { ids.contains($0.id) }
    }

    /// Today's open tasks planned for an earlier day: what "Move to today" picks up.
    var earlier: [TaskItem] {
        guard isToday else { return [] }
        return outline.open.filter { $0.depth == 0 && ($0.task.start.map { $0 < today } ?? false) }.map(\.task)
    }

    /// Whether the selected list still shows this task.
    func contains(_ taskID: String) -> Bool {
        (outline.open + outline.completed).contains { $0.task.id == taskID }
    }

    /// Direct subtasks of `taskID`, in order.
    func subtasks(of taskID: String) -> [TaskItem] {
        taskID == selectedTaskID ? selectedSubtasks : (run { try store.subtasks(id: taskID) } ?? [])
    }

    // MARK: Sync and pairing

    func syncNow() { store.syncNow() }

    fileprivate func didChangeSyncState(_ state: SyncState) { syncState = state }

    @discardableResult
    func pair(serverURL: String, code: String, deviceName: String) async -> Bool {
        let store = store
        guard let info = await runAsync({ try await store.pair(serverUrl: serverURL, code: code, deviceName: deviceName) })
        else { return false }
        syncInfo = info
        return true
    }

    func unpair() async {
        let store = store
        await runAsync { try await store.unpair() }
        syncInfo = nil
        syncState = nil
    }

    func createPairingCode() async -> PairingCode? {
        let store = store
        return await runAsync { try await store.createPairingCode() }
    }

    /// Lets an AI agent in; its token is only known now.
    func addAgent(_ name: String) async -> NewAgent? {
        let store = store
        return await runAsync { try await store.addAgent(name: name) }
    }

    func devices() async -> [Device] {
        let store = store
        return await runAsync { try await store.devices() } ?? []
    }

    func shares(of listID: String) async -> [ListShare] {
        let store = store
        return await runAsync { try await store.shares(listId: listID) } ?? []
    }

    /// A new link (copied to the clipboard by the caller).
    func shareList(_ listID: String, canEdit: Bool) async -> ListShare? {
        let store = store
        return await runAsync { try await store.shareList(listId: listID, canEdit: canEdit) }
    }

    func revokeShare(_ share: ListShare) async {
        let store = store
        await runAsync { try await store.revokeShare(id: share.id) }
    }

    func revoke(_ device: Device) async {
        guard !device.isCurrent else { return await unpair() }
        let store = store
        await runAsync { try await store.revokeDevice(id: device.id) }
    }

    // MARK: Smart lists and tags

    /// Saves a smart list and shows it.
    @discardableResult
    func addList(_ title: String, query: String) -> String? {
        guard let id = run({ try store.createView(title: title, query: query) }) else { return nil }
        selectedListID = id
        return id
    }

    func updateList(_ id: String, title: String, query: String) {
        run { try store.updateView(id: id, title: title, query: query) }
    }

    func deleteList(_ id: String) {
        if selectedListID == id { showList(homeListID == id ? inboxID : homeListID) }
        run { try store.deleteView(id: id) }
    }

    /// Moves the list at `source` of `shown` (some or all of the lists) as `onMove` says: before
    /// the one at `destination`, or last.
    func moveList(in shown: [TaskView], from source: IndexSet, to destination: Int) {
        guard let from = source.first else { return }
        let before = destination < shown.count ? shown[destination].id : nil
        run { try store.moveView(id: shown[from].id, before: before) }
    }

    func setListHidden(_ id: String, _ hidden: Bool) {
        run { try store.setViewHidden(id: id, hidden: hidden) }
    }

    /// `nil` when `query` is a valid filter, else what's wrong.
    func checkQuery(_ query: String) -> String? { store.checkQuery(query: query) }

    func countQuery(_ query: String) -> Int { Int(run { try store.countQuery(query: query, today: today) } ?? 0) }

    /// The GitHub repositories a list can show, as `owner/name`.
    var repos: [String] { store.repos() }

    /// Those that finish a filter ending in `@…`.
    func completeRepo(_ query: String) -> [RepoCompletion] { store.completeRepo(query: query) }

    func removeRepo(_ task: TaskItem) {
        run { try store.setRepo(id: task.id, repo: nil) }
    }

    func renameTag(_ old: String, to new: String) {
        guard !new.trimmingCharacters(in: .whitespaces).isEmpty else { return }
        run { try store.renameTag(old: old, new: new) }
        if selectedListID == "#" + old { selectedListID = "#" + normalizeTag(tag: new) }
    }

    func deleteTag(_ tag: String) {
        if selectedListID == "#" + tag { selectedListID = inboxID }
        run { try store.deleteTag(tag: tag) }
    }

    func setTags(_ id: String, _ tags: [String]) {
        run { try store.setTags(id: id, tags: tags) }
    }

    // MARK: Tasks

    func requestAddFieldFocus() { addFieldFocusRequests += 1 }

    func addTask(_ title: String) {
        addTask(title, to: selectedListID ?? inboxID)
    }

    /// `parentID` is a view (the task gets what it shows) or, for a subtask, a task.
    func addTask(_ title: String, to parentID: String) {
        guard !title.trimmingCharacters(in: .whitespaces).isEmpty else { return }
        run { _ = try store.addTask(target: parentID, title: title, today: today) }
    }

    func rename(_ id: String, to title: String) {
        let title = title.trimmingCharacters(in: .whitespaces)
        guard !title.isEmpty else { return }
        run { try store.rename(id: id, title: title) }
    }

    func setNotes(_ id: String, _ notes: String) {
        run { try store.setNotes(id: id, notes: notes) }
    }

    /// Starts editing a title in the list. GitHub names a linked one: its info opens instead.
    func editTitle(_ id: String) {
        if tasks([id]).first?.link == nil {
            editingTaskID = id
        } else {
            selectedTaskID = id
            showsInspector = true
        }
    }

    /// Makes a task that follows GitHub a normal one.
    func unlink(_ task: TaskItem) {
        run { try store.unlink(id: task.id) }
    }

    /// Whether an issue can be opened from it: one that is open, doesn't repeat and follows none.
    func canBecomeIssue(_ task: TaskItem) -> Bool {
        syncInfo != nil && task.link == nil && task.repeat == nil && task.completedAt == nil
    }

    func issueDraft(_ id: String) -> IssueDraft? { run { try store.issueDraft(taskId: id) } }

    /// The owner's GitHub as the server has it, or why it can't be asked.
    func github() async -> (status: GithubStatus?, problem: String?) {
        let store = store
        do { return (try await store.github(), nil) } catch { return (nil, Self.describe(error)) }
    }

    /// Opens an issue; returns why it didn't work, if so.
    func openIssue(_ taskID: String, in repo: GithubRepo, _ draft: IssueDraft) async -> String? {
        let store = store
        do {
            _ = try await store.issueFromTask(taskId: taskID, repoId: repo.id, draft: draft)
            return nil
        } catch { return Self.describe(error) }
    }

    func toggle(_ task: TaskItem) {
        refreshToday()
        run { try store.setCompleted(id: task.id, completed: task.completedAt == nil, today: today) }
    }

    /// What quick add would make of `text`, for highlighting and chips.
    func parse(_ text: String, dismissed: [String] = []) -> ParsedTask? {
        guard !text.trimmingCharacters(in: .whitespaces).isEmpty else { return nil }
        return run { try store.parseTask(input: text, today: today, minute: Self.nowMinute, dismissed: dismissed) }
    }

    /// Minutes after midnight now, for "in 2 hours" and snoozing.
    static var nowMinute: UInt32 {
        let c = Calendar.current.dateComponents([.hour, .minute], from: .now)
        return UInt32((c.hour ?? 0) * 60 + (c.minute ?? 0))
    }

    /// Adds typed input with its dates and tags parsed out, to `parentID` or the selected view (which
    /// gives it its tags, Today's date…), and opens an issue in the `repo` shown with it. Several lines
    /// (pasted) make a task each. Returns whether it was added.
    @discardableResult
    func quickAdd(_ text: String, dismissed: [String] = [], to parentID: String? = nil, repo: RepoAsk? = nil) -> Bool {
        guard !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return false }
        refreshToday()
        let target = parentID ?? addTarget
        var added = false
        if text.trimmingCharacters(in: .whitespacesAndNewlines).contains("\n") {
            run {
                _ = try store.quickAddLines(target: target, text: text, today: today, minute: Self.nowMinute)
                added = true
            }
            return added
        }
        run {
            _ = try store.quickAdd(target: target, input: text, today: today, minute: Self.nowMinute, dismissed: dismissed, confirmed: repo)
            added = true
        }
        return added
    }

    /// Where quick add puts tasks.
    private var addTarget: String { isSearching ? inboxID : selectedListID ?? inboxID }

    /// The GitHub repository a quick-added task would be in, and whether that opens an issue.
    func quickAddRepo(_ draft: TaskDraft, to parentID: String? = nil) -> RepoAsk? {
        (try? store.quickAddRepo(target: parentID ?? addTarget, input: draft.text, today: today, dismissed: draft.dismissed)) ?? nil
    }

    /// Adds the draft and clears it, unless it's to be published first (see ``TaskDraft/confirm(_:)``).
    func submit(_ draft: inout TaskDraft, to parentID: String? = nil) {
        let repo = quickAddRepo(draft, to: parentID)
        guard draft.confirm(repo) else { return }
        if quickAdd(draft.text, dismissed: draft.dismissed, to: parentID, repo: repo) { draft.clear() }
    }

    /// Takes the start date, time, deadline, Someday and repeat out of `text` ("fri 9am by mon every
    /// week"); blank clears them.
    func setSchedule(_ id: String, _ text: String) {
        guard let p = parse(text) else {
            run { try store.setSchedule(id: id, start: nil, time: nil, deadline: nil, someday: false, repeat: nil) }
            return
        }
        run { try store.setSchedule(id: id, start: p.start, time: p.time, deadline: p.deadline, someday: p.someday, repeat: p.repeat) }
    }

    /// Only the deadline, from words ("fri", "end of month"); blank clears it.
    func setDeadline(_ task: TaskItem, _ text: String) {
        var deadline: String?
        if !text.trimmingCharacters(in: .whitespaces).isEmpty {
            guard let p = parse(text), let day = p.start ?? p.deadline else { return }
            deadline = day
        }
        run { try store.setSchedule(id: task.id, start: task.start, time: task.time, deadline: deadline, someday: task.someday, repeat: task.repeat) }
    }

    func setSomeday(_ task: TaskItem) {
        run { try store.setSchedule(id: task.id, start: nil, time: nil, deadline: task.deadline, someday: true, repeat: task.repeat) }
    }

    func snooze(_ ids: [String], _ to: Snooze) {
        refreshToday()
        run { _ = try store.snooze(ids: ids, to: to, today: today, minute: Self.nowMinute) }
    }

    /// What slipped past its day comes to today, in one undo step.
    func moveToToday(_ ids: [String]) {
        guard !ids.isEmpty else { return }
        refreshToday()
        run { try store.reschedule(ids: ids, start: today) }
    }

    /// Open top-level tasks a view shows now (for processing the Inbox).
    func viewTasks(_ id: String) -> [TaskItem] {
        (run { try store.viewOutline(view: id, today: today) }?.open ?? []).filter { $0.depth == 0 }.map(\.task)
    }

    func logbook() -> [TaskItem] { run { try store.logbook(limit: 300) } ?? [] }

    func setPriority(_ id: String, _ priority: UInt8) {
        run { try store.setPriority(id: id, priority: priority) }
    }

    func setSort(_ listID: String, _ sort: TaskSort) {
        run { try store.setViewSort(id: listID, sort: sort) }
    }

    func toggleSelected() { toggle(selectedTasks) }

    /// Completes those still open; when they all are done, reopens them. One undo step, as for all
    /// that's done to several tasks here.
    func toggle(_ tasks: [TaskItem]) {
        // GitHub completes the linked ones.
        let tasks = tasks.filter { $0.link == nil }
        guard !tasks.isEmpty else { return }
        refreshToday()
        let completed = tasks.contains { $0.completedAt == nil }
        run { try store.setCompletedAll(ids: tasks.map(\.id), completed: completed, today: today) }
    }

    func setSomeday(_ ids: [String]) { run { try store.setSomedayAll(ids: ids) } }

    func setPriority(_ ids: [String], _ priority: UInt8) { run { try store.setPriorityAll(ids: ids, priority: priority) } }

    func setTag(_ ids: [String], _ tag: String, on: Bool) {
        guard !normalizeTag(tag: tag).isEmpty else { return }
        run { try store.setTagAll(ids: ids, tag: tag, on: on) }
    }

    func delete(ids: [String]) {
        guard !ids.isEmpty else { return }
        selectedTaskIDs.subtract(ids)
        run { try store.deleteAll(ids: ids) }
    }

    func delete(id: String) {
        if selectedTaskID == id { selectedTaskID = nil }
        run { try store.deleteItem(id: id) }
    }

    func deleteSelected() {
        delete(ids: selectedTasks.map(\.id))
    }

    /// Drag and drop within the open tasks: `destination` is an index into `outline.open` (before
    /// the move). The task stays under its parent, placed before the next sibling at the drop point.
    func moveOpenRow(from source: Int, to destination: Int) {
        let rows = outline.open
        let moving = rows[source]
        let anchor = rows[destination...].first {
            $0.depth == moving.depth && (moving.depth == 0 || $0.task.parentId == moving.task.parentId) && $0.task.id != moving.task.id
        }
        place(moving.task, before: anchor?.task.id)
    }

    /// ⌘↑ / ⌘↓: swaps the selected task with its previous or next open sibling.
    func moveSelected(by offset: Int) {
        guard let task = selectedTask, task.completedAt == nil else { return }
        let depth = outline.open.first { $0.task.id == task.id }?.depth ?? 0
        let siblings = outline.open.filter { $0.depth == depth && (depth == 0 || $0.task.parentId == task.parentId) }.map(\.task)
        guard let index = siblings.firstIndex(where: { $0.id == task.id }) else { return }
        let target = index + offset
        guard siblings.indices.contains(target) else { return }
        // Moving down means landing before the sibling after the next one.
        let anchorIndex = offset < 0 ? target : target + 1
        place(task, before: siblings.indices.contains(anchorIndex) ? siblings[anchorIndex].id : nil)
    }

    /// Hides a task's subtasks in the lists, or shows them.
    func collapse(_ id: String, _ hide: Bool) {
        guard hide != collapsed.contains(id) else { return }
        if hide { collapsed.insert(id) } else { collapsed.remove(id) }
        // Deleted tasks drop out here, so the set doesn't grow forever.
        collapsed = collapsed.filter { (try? store.taskById(id: $0)) != nil }
        UserDefaults.standard.set(Array(collapsed), forKey: Self.collapsedKey)
        reloadTasks()
    }

    /// ← / →: hides or shows the selected task's subtasks. False when it has none to hide or show.
    func collapseSelected(_ hide: Bool) -> Bool {
        guard let id = selectedTaskID, !isSearching,
              let row = (outline.open + outline.completed).first(where: { $0.task.id == id }),
              row.subtasks > 0, hide != collapsed.contains(id)
        else { return false }
        collapse(id, hide)
        return true
    }

    /// Shows a task that may be under collapsed ones.
    private func uncover(_ id: String) {
        var parent = (try? store.taskById(id: id))?.parentId
        while let id = parent {
            collapse(id, false)
            parent = (try? store.taskById(id: id))?.parentId
        }
    }

    /// Opens the inline field for a subtask under `taskID` (the selected task by default).
    func beginSubtask(of taskID: String? = nil) {
        guard let id = taskID ?? selectedTaskID, !isDateView,
              outline.open.contains(where: { $0.task.id == id })
        else { return }
        editingTaskID = nil
        collapse(id, false)
        addingSubtaskTo = id
    }

    /// Tab / ⌘]: the selected task becomes a subtask of the one above it.
    func indentSelected() {
        guard let id = selectedTaskID, !isDateView, let view = selectedListID else { return }
        run { _ = try store.indentInView(view: view, id: id, today: today) }
        // It would vanish under a collapsed one, and with it the selection.
        uncover(id)
        selectedTaskID = id
    }

    /// ⇧Tab / ⌘[: the selected subtask moves out a level.
    func outdentSelected() {
        guard let id = selectedTaskID, !isDateView, let view = selectedListID else { return }
        run { _ = try store.outdentInView(view: view, id: id) }
    }

    private func place(_ task: TaskItem, before anchor: String?) {
        let atTop = outline.open.contains { $0.task.id == task.id && $0.depth == 0 }
        if atTop, let view = selectedListID {
            run { try store.moveInView(view: view, id: task.id, beforeId: anchor, today: today) }
        } else {
            run { try store.moveTaskBefore(id: task.id, parentId: task.parentId, beforeId: anchor) }
        }
    }

    // MARK: Habits

    var selectedHabit: HabitSummary? { shownHabits.first { $0.habit.id == selectedHabitID } }

    /// Today's habits on the to-do and not done yet, as of `clock`: the badge.
    var pendingHabits: Int { habits.count { $0.pendingAt(clock, loadedAt: habitsLoadedAt) } }

    /// The habits on today's to-do, done ones included, for the top of Today.
    var todayHabits: [HabitSummary] { habits.filter(\.onToday) }

    /// Shows a habit in Habits, with its inspector open (from Today).
    func openHabit(_ id: String) {
        selection = .habits
        selectedHabitID = id
        showsInspector = true
    }

    @discardableResult
    func addHabit(_ title: String) -> String? {
        pageSearch = ""
        guard !title.trimmingCharacters(in: .whitespaces).isEmpty else { return nil }
        return run { try store.createHabit(title: title, goal: 1, days: everyDay()) }
    }

    func updateHabit(_ habit: Habit) {
        run {
            if let rule = habit.timed {
                try store.updateTimedHabit(id: habit.id, title: habit.title, minutes: habit.goal, days: habit.days, rule: rule)
            } else {
                try store.updateHabit(id: habit.id, title: habit.title, goal: habit.goal, days: habit.days, period: habit.period)
            }
        }
    }

    /// A check-in until the goal is met, then taking the last one back; on `day`, today by default.
    func toggleHabit(_ id: String, day: String? = nil) {
        run { _ = try store.toggleHabit(id: id, date: day ?? today) }
    }

    /// A timed habit, starting as "at least 1 h on, normally off"; the inspector sets the rest.
    func addTimedHabit(_ title: String) -> String? {
        pageSearch = ""
        guard !title.trimmingCharacters(in: .whitespaces).isEmpty else { return nil }
        let rule = TimedRule(atMostOff: false, usualOn: false, nudgeMinutes: 0)
        return run { try store.createTimedHabit(title: title, minutes: 60, days: everyDay(), rule: rule) }
    }

    /// It's been on (or off) since `from`, or from `from` until `to`: backdating and timeline fixes.
    func setHabitState(_ id: String, on: Bool, from: Date, to: Date? = nil) {
        let now = Self.nowMs()
        let ms = { (d: Date) in Int64(d.timeIntervalSince1970 * 1000) }
        run { try store.setHabitState(id: id, on: on, from: min(ms(from), now), to: to.map(ms), now: now) }
    }

    /// The stretches of today, up to now.
    func habitTimeline(_ id: String) -> [TimeSegment] {
        run { try store.habitTimeline(id: id, date: today, nowMs: Self.nowMs(), utcOffsetMinutes: Self.utcOffsetMinutes()) } ?? []
    }

    // ---- trash ----

    var trash: [TrashItem] { run { try store.trash() } ?? [] }

    func restoreFromTrash(_ id: String) { run { try store.restoreFromTrash(id: id) } }

    func deleteForever(_ id: String) { run { try store.deleteForever(id: id) } }

    @discardableResult
    func emptyTrash() -> UInt32 { run { try store.emptyTrash() } ?? 0 }

    /// A timed habit: on (or off) from now.
    func switchHabit(_ id: String, on: Bool) {
        let now = Self.nowMs()
        run { try store.setHabitState(id: id, on: on, from: now, to: nil, now: now) }
    }

    static func nowMs() -> Int64 { Int64(Date().timeIntervalSince1970 * 1000) }

    /// Minutes east of UTC right now (UTC+1 = 60), how the core places local days.
    static func utcOffsetMinutes() -> Int32 { Int32(TimeZone.current.secondsFromGMT() / 60) }

    func logHabit(_ id: String, _ delta: Int64, day: String? = nil) {
        run { _ = try store.logHabit(id: id, date: day ?? today, delta: delta) }
    }

    /// The seven days Habits shows, oldest first: the last ones up to today, or the week before those
    /// (and so on) that `habitDay` is in.
    var habitDays: [String] {
        let now = Self.dayFormatter.date(from: today) ?? .now
        let weeks = daysBack(habitDay) / 7
        return (weeks * 7..<weeks * 7 + 7).reversed().compactMap { back in
            Calendar.current.date(byAdding: .day, value: -back, to: now).map(Self.dayString)
        }
    }

    private func daysBack(_ day: String) -> Int {
        guard let from = Self.dayFormatter.date(from: day), let now = Self.dayFormatter.date(from: today) else { return 0 }
        return max(Calendar.current.dateComponents([.day], from: from, to: now).day ?? 0, 0)
    }

    /// Shows the day `days` after the one shown (before, when negative), never past today.
    func stepHabitDay(by days: Int) {
        let now = Self.dayFormatter.date(from: today) ?? .now
        let back = max(daysBack(habitDay) - days, 0)
        habitDay = Calendar.current.date(byAdding: .day, value: -back, to: now).map(Self.dayString) ?? today
    }

    func deleteHabit(_ id: String) {
        if selectedHabitID == id { selectedHabitID = nil }
        run { try store.deleteHabit(id: id) }
    }

    func moveHabit(from source: Int, to destination: Int) {
        let moved = shownHabits[source]
        var order = shownHabits
        order.move(fromOffsets: [source], toOffset: destination)
        // Habits on hold stay last, whatever their place among the others.
        run { try store.placeHabit(id: moved.habit.id, shown: order.filter { $0.onHold == moved.onHold }.map(\.habit.id)) }
    }

    /// Reminds about the habit at `minutes` after midnight, on days it's still to do; nil doesn't.
    func setHabitReminder(_ id: String, _ minutes: UInt32?) {
        run { try store.setHabitReminder(id: id, minutes: minutes) }
    }

    /// Puts the habit on hold as of today (never due, its streak waits), or takes it up again.
    func setHabitHeld(_ id: String, _ held: Bool) {
        run { held ? try store.holdHabit(id: id, today: today) : try store.takeUpHabit(id: id, today: today) }
    }

    /// On hold as of today, whatever day is shown.
    func isHabitHeld(_ id: String) -> Bool { habits.contains { $0.habit.id == id && $0.onHold } }

    /// Check-ins per day (`YYYY-MM-DD`) from `from` through today.
    func habitHistory(_ id: String, from: Date) -> [String: UInt32] {
        let days = run { try store.habitDays(id: id, from: Self.dayString(from), to: today, nowMs: Self.nowMs(), utcOffsetMinutes: Self.utcOffsetMinutes()) } ?? []
        return Dictionary(uniqueKeysWithValues: days.map { ($0.date, $0.count) })
    }

    /// Picks up a new day (midnight, or waking up the next morning).
    func refreshToday() {
        let now = Self.dayString(.now)
        guard now != today else { return }
        let wasToday = isHabitToday
        today = now
        // Showing today carries on to the new one; a past day stays put for a week.
        if wasToday || daysBack(habitDay) >= 7 { habitDay = now }
        calendar.reload()
        reloadHabits()
        reloadTasks()
    }

    /// Parses `YYYY-MM-DD` as local midnight.
    static let dayFormatter: DateFormatter = {
        let f = DateFormatter()
        f.calendar = Calendar(identifier: .gregorian)
        f.locale = Locale(identifier: "en_US_POSIX")
        f.dateFormat = "yyyy-MM-dd"
        return f
    }()

    // ---- export ----

    /// Asks where, then writes everything as readable JSON.
    func exportJSON() {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = "not-export-\(today).json"
        panel.allowedContentTypes = [.json]
        guard panel.runModal() == .OK, let url = panel.url,
              let json = run({ try store.exportJson(today: today) }) else { return }
        do { try Data(json.utf8).write(to: url) } catch { errorMessage = error.localizedDescription }
    }

    /// Asks where, then writes everything, pictures too, as one file. Returns what to say about it
    /// (pictures that aren't on this Mac are left out), or nil when nothing was saved.
    func saveBackup() -> String? {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = "not-backup-\(today).notbackup"
        guard panel.runModal() == .OK, let url = panel.url,
              let missing = run({ try writeBackup(to: url) }) else { return nil }
        switch missing {
        case 0: return "Backup saved"
        case 1: return "Backup saved, without a picture that isn't on this Mac"
        default: return "Backup saved, without \(missing) pictures that aren't on this Mac"
        }
    }

    /// Writes the backup beside its place first, so a failure halfway leaves an older one there alone.
    private func writeBackup(to url: URL) throws -> UInt32 {
        let files = FileManager.default
        let folder = try files.url(for: .itemReplacementDirectory, in: .userDomainMask, appropriateFor: url, create: true)
        defer { try? files.removeItem(at: folder) }
        let written = folder.appendingPathComponent(url.lastPathComponent)
        let missing = try store.saveBackup(path: written.path)
        _ = try files.replaceItemAt(url, withItemAt: written)
        return missing
    }

    /// Merges a backup file in, like a sync.
    func restoreBackup() {
        let panel = NSOpenPanel()
        panel.allowsMultipleSelection = false
        guard panel.runModal() == .OK, let url = panel.url else { return }
        run { try store.restoreBackup(path: url.path) }
    }

    /// Imports a Todoist project CSV or a TickTick backup the user picks. Returns what came in
    /// ("Added 12 tasks from Todoist"), or nil when nothing did (an error shows instead).
    func importTasks() -> String? {
        let panel = NSOpenPanel()
        panel.allowsMultipleSelection = false
        panel.allowedContentTypes = [.commaSeparatedText, .plainText]
        panel.message = "Choose a Todoist project export or a TickTick backup (CSV)."
        guard panel.runModal() == .OK, let url = panel.url else { return nil }
        do {
            let text = try String(contentsOf: url, encoding: .utf8)
            guard let report = run({
                try store.importTasks(text: text, fileName: url.lastPathComponent, today: today, utcOffsetMinutes: Self.utcOffsetMinutes())
            }) else { return nil }
            let from = report.source == .todoist ? "Todoist" : "TickTick"
            let added = report.added == 1 ? "1 task" : "\(report.added) tasks"
            let skipped = report.skippedDone == 0 ? "" : ", left out \(report.skippedDone) done"
            return "Added \(added) from \(from)\(skipped)."
        } catch {
            errorMessage = error.localizedDescription
            return nil
        }
    }

    // ---- reminders ----

    /// Open tasks starting at a time: what reminders are set for.
    func reminderTasks() -> [TaskItem] {
        run { try store.timedTasks() } ?? []
    }

    /// Open tasks for `day` (Today as of then), for the morning summary.
    func reminderDue(on day: String) -> [TaskItem] {
        (run { try store.viewOutline(view: todayID, today: day) }?.open ?? []).filter { $0.depth == 0 }.map(\.task)
    }

    /// Titles of habits due on `day` and not done yet.
    func reminderHabitsLeft(on day: String) -> [String] {
        (run { try store.habits(date: day, nowMs: Self.nowMs(), utcOffsetMinutes: Self.utcOffsetMinutes()) } ?? []).filter { $0.due && !$0.done }.map(\.habit.title)
    }

    /// Habits as of `day`, for the reminders at their own times.
    func reminderHabits(on day: String) -> [HabitSummary] {
        run { try store.habits(date: day, nowMs: Self.nowMs(), utcOffsetMinutes: Self.utcOffsetMinutes()) } ?? []
    }

    /// From a notification's Done button.
    func complete(taskID: String) {
        run { try store.setCompleted(id: taskID, completed: true, today: today) }
    }

    /// From clicking a notification: the task in its list, selected.
    func reveal(taskID: String) {
        guard run({ try store.taskById(id: taskID) }) != nil else { return }
        selection = .today
        uncover(taskID)
        selectedTaskID = taskID
        NSApp.activate()
    }

    static func dayString(_ date: Date) -> String {
        let c = Calendar.current.dateComponents([.year, .month, .day], from: date)
        return String(format: "%04d-%02d-%02d", c.year ?? 0, c.month ?? 0, c.day ?? 0)
    }

    // MARK: Notes

    /// The folder shown, if any (`nil` for All Notes too).
    var selectedFolderID: String? {
        if case let .notes(id) = selection { id } else { nil }
    }

    var selectedNote: NoteSummary? { notes.first { $0.id == selectedNoteID } }

    func folderTitle(_ id: String?) -> String {
        id.flatMap { id in folders.first { $0.id == id }?.title } ?? "Notes"
    }

    func newNote() {
        noteSearch = ""
        guard let id = run({ try store.createNote(folderId: selectedFolderID, body: "") }) else { return }
        selectedNoteID = id
        editorFocusRequests += 1
    }

    func noteBody(_ id: String) -> String {
        run { try store.noteBody(id: id) } ?? ""
    }

    func setNoteBody(_ id: String, _ body: String) {
        run { try store.setNoteBody(id: id, body: body) }
    }

    /// The body to open the editor with (notes from earlier versions brought up to date).
    func openNote(_ id: String) -> String {
        run { try store.openNote(id: id) } ?? ""
    }



    /// Keeps image data (downscaled first) for notes; its id, for `imageMarkup`.
    func addImage(_ data: Data) -> String? {
        run { try store.addImage(bytes: data) }
    }

    /// From Services: a task in the Inbox, a link kept in its notes.
    @discardableResult
    func addSharedTask(title: String, link: String) -> String? {
        refreshToday()
        guard let id = run({ try store.addTask(target: inboxID, title: title, today: today) }) else { return nil }
        if !link.isEmpty { run { try store.setNotes(id: id, notes: link) } }
        return id
    }

    /// From Services: a note from text and pictures (downscaled), pictures after the text.
    @discardableResult
    func addSharedNote(body: String, images: [Data]) -> String? {
        let pictures = images.compactMap { NoteImageEncoder.encode($0) }.compactMap { addImage($0) }.map { imageMarkup(id: $0) }
        let all = ([body.isEmpty ? nil : body] + pictures).compactMap { $0 }.joined(separator: "\n")
        guard !all.isEmpty else { return nil }
        return run { try store.createNote(folderId: nil, body: all) }
    }

    /// Picks image files and puts them into the open note at the caret.
    func pickImagesForNote() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.image]
        panel.allowsMultipleSelection = true
        panel.message = "Add images to the note"
        guard panel.runModal() == .OK else { return }
        for url in panel.urls {
            guard let data = try? Data(contentsOf: url), let encoded = NoteImageEncoder.encode(data), let id = addImage(encoded) else { continue }
            imageToInsert = (id, (imageToInsert?.request ?? 0) + 1)
        }
    }

    /// Makes tasks of the checklist items `start..<end` (UTF-16) touches in `body` (saved with
    /// them), tagged `tag` ("" for one from the heading), or untagged (Inbox) when nil. The lines
    /// stay as they are; the tasks are a copy.
    func checklistToTasks(_ noteID: String, _ body: String, start: Int, end: Int, tag: String?) -> Bool {
        run {
            try store.checklistToTasks(noteId: noteID, body: body, start: UInt32(start), end: UInt32(end), tag: tag)
        } != nil
    }

    func togglePin(_ note: NoteSummary) {
        run { try store.setNotePinned(id: note.id, pinned: !note.pinned) }
    }

    func moveNote(_ id: String, to folderID: String?) {
        run { try store.moveNote(id: id, folderId: folderID) }
    }

    /// How the shown folder, or All Notes, sorts its notes (synced, like on the phone).
    var noteSort: NoteSort {
        guard let folder = selectedFolderID else { return allNotesSort }
        return folders.first { $0.id == folder }?.sort ?? .edited
    }

    func setNoteSort(_ sort: NoteSort) {
        run { try store.setNoteSort(folderId: selectedFolderID, sort: sort) }
    }

    /// Notes dropped into the shown folder's list at `index` (of `notes`). Notes from elsewhere join
    /// the folder first. The folder switches to manual order.
    func dropNotes(_ ids: [String], at index: Int) {
        guard let folder = selectedFolderID, noteSearch.isEmpty else { return }
        for id in ids {
            guard let note = notes.first(where: { $0.id == id }) ?? searchAll(id) else { continue }
            if note.folderId != folder { run { try store.moveNote(id: id, folderId: folder) } }
            // Pinned notes stay above the others, so anchor within the same group.
            let anchor = notes[min(index, notes.count)...].first { $0.id != id && $0.pinned == note.pinned }
            run { try store.moveNoteBefore(id: id, beforeId: anchor?.id) }
        }
    }

    private func searchAll(_ id: String) -> NoteSummary? {
        (run { try store.notes(folderId: nil) } ?? []).first { $0.id == id }
    }

    func deleteNote(_ id: String) {
        if selectedNoteID == id { selectedNoteID = nil }
        run { try store.deleteNote(id: id) }
    }

    /// Leaving a note nobody typed into removes it, like Notes does.
    func discardIfEmpty(_ id: String) {
        guard notes.contains(where: { $0.id == id }),
              noteBody(id).trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        else { return }
        run { try store.deleteNote(id: id) }
    }

    @discardableResult
    func addFolder(in parentID: String? = nil) -> String? {
        guard let id = run({ try store.createFolder(parentId: parentID, title: "New Folder") }) else { return nil }
        selection = .notes(id)
        return id
    }

    func renameFolder(_ id: String, to title: String) {
        let title = title.trimmingCharacters(in: .whitespaces)
        guard !title.isEmpty else { return }
        run { try store.renameFolder(id: id, title: title) }
    }

    func moveFolder(_ id: String, into parentID: String?) {
        run { try store.moveFolder(id: id, parentId: parentID) }
    }

    func deleteFolder(_ id: String) {
        if selectedFolderID == id { selection = .notes(nil) }
        run { try store.deleteNote(id: id) }
    }

    /// ⌘N: a new task, habit, note or workout, depending on what is shown.
    func newItem() {
        switch selection {
        case .notes: newNote()
        case .workouts: newWorkout()
        default: requestAddFieldFocus()
        }
    }

    // MARK: Workouts

    /// A session for today, or the one already started today.
    func newWorkout(title: String = "") {
        pageSearch = ""
        refreshToday()
        guard let id = run({ try store.createWorkout(date: today, title: title) }) else { return }
        selectedWorkoutID = id
    }

    func repeatWorkout(_ id: String) {
        pageSearch = ""
        refreshToday()
        guard let copy = run({ try store.repeatWorkout(fromId: id, date: today) }) else { return }
        selectedWorkoutID = copy
    }

    func updateWorkout(_ id: String, date: String, title: String) {
        run { try store.updateWorkout(id: id, date: date, title: title) }
    }

    func deleteWorkout(_ id: String) {
        if selectedWorkoutID == id { selectedWorkoutID = nil }
        run { try store.deleteWorkout(id: id) }
    }

    @discardableResult
    func addExercise(_ name: String, to workoutID: String) -> String? {
        guard !name.trimmingCharacters(in: .whitespaces).isEmpty else { return nil }
        return run { try store.addExercise(workoutId: workoutID, name: name, sets: "") }
    }

    func updateExercise(_ id: String, name: String, sets: String) {
        run { try store.updateExercise(id: id, name: name, sets: sets) }
    }

    func setExerciseDone(_ id: String, _ done: Bool) {
        run { try store.setExerciseDone(id: id, done: done) }
    }

    func deleteExercise(_ id: String) {
        run { try store.deleteExercise(id: id) }
    }

    func moveExercise(_ id: String, to index: Int) {
        run { try store.moveExercise(id: id, index: UInt32(max(index, 0))) }
    }

    func exerciseHistory(_ name: String) -> [ExerciseLog] {
        run { try store.exerciseHistory(name: name, limit: 30) } ?? []
    }

    func searchExercises(_ query: String, limit: Int = 8) -> [CatalogExercise] {
        store.searchExercises(query: query, limit: UInt32(limit))
    }

    func exerciseInfo(_ name: String) -> CatalogExercise? {
        // Read so views showing a link redraw when it changes; the store itself isn't observed.
        _ = linksRevision
        return store.exerciseInfo(name: name)
    }

    /// Bumped by each link change, so views calling ``exerciseInfo(_:)`` redraw.
    private(set) var linksRevision = 0

    /// `nil` unlinks the name from the catalogue.
    func linkExercise(_ name: String, to catalogID: String?) {
        run { try store.linkExercise(name: name, catalogId: catalogID) }
        linksRevision += 1
    }

    /// Adds sessions from a text log (demo data); returns how many.
    private func importWorkouts(_ text: String) -> Int {
        refreshToday()
        return Int(run { try store.importWorkouts(text: text, today: today) } ?? 0)
    }

    // MARK: Undo

    func undo() { run { _ = try store.undo() } }

    /// First run → Start fresh: a few tasks that show the basics.
    func addStarterTasks() { run { _ = try store.addStarterTasks(today: today) } }

    /// Puts a completed task back in its list, open (from the Logbook).
    func restore(_ task: TaskItem) {
        run { try store.setCompleted(id: task.id, completed: false, today: today) }
    }

    func redo() { run { _ = try store.redo() } }

    /// `not://add?title=Milk[&list=Groceries]` (`not-dev://` in debug builds) — the smart
    /// list is matched by title, else the Inbox; `#tags` in the title work as in quick add.
    func handle(url: URL) {
        guard url.scheme == "not" || url.scheme == "not-dev", url.host() == "add",
              let items = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems,
              let title = items.first(where: { $0.name == "title" })?.value
        else { return }
        let listName = items.first { $0.name == "list" }?.value ?? ""
        let target = lists.first { $0.title.caseInsensitiveCompare(listName) == .orderedSame }?.id ?? inboxID
        quickAdd(title, to: target)
    }

    // MARK: Reading

    fileprivate func reload() {
        imageVersion += 1
        reminders.reschedule()
        guard let lists = run({ try store.views(today: today) }) else { return }
        self.lists = lists
        canUndo = store.canUndo()
        canRedo = store.canRedo()
        tags = run { try store.tags() } ?? []
        dueCount = Int(lists.first { $0.id == todayID }?.openCount ?? 0)
        switch selection {
        case .today, .upcoming:
            reloadTasks()
        case .habits, .workouts:
            break
        case .notes:
            break // reloadNotes() handles deleted folders.
        case let .list(id) where lists.contains(where: { $0.id == id }) || tags.contains(where: { "#" + $0.name == id }):
            reloadTasks()
        default:
            showList(homeListID)
        }
        reloadPanel()
        reloadHabits()
        reloadNotes()
        reloadWorkouts()
    }

    private func reloadWorkouts() {
        workouts = run { try store.workouts() } ?? []
        exerciseNames = run { try store.exerciseNames() } ?? []
        if let now = parseDay(today) {
            let weekday = (Calendar.current.component(.weekday, from: now) + 5) % 7 // Monday = 0
            let monday = Calendar.current.date(byAdding: .day, value: -weekday, to: now) ?? now
            weekMuscles = run { try store.muscleSets(from: Self.dayString(monday), to: today) } ?? []
        }
        if let id = selectedWorkoutID, !workouts.contains(where: { $0.id == id }) {
            selectedWorkoutID = nil
        }
        reloadWorkout()
    }

    private func reloadWorkout() {
        workout = selectedWorkoutID.flatMap { id in run { try store.workout(id: id) } }
    }

    private func reloadNotes() {
        allNotesSort = store.allNotesSort()
        folders = run { try store.folders() } ?? []
        if case let .notes(id?) = selection, !folders.contains(where: { $0.id == id }) {
            // The folder was deleted, possibly on another device.
            selection = .notes(nil)
            return
        }
        guard case let .notes(folder) = selection else {
            noteCount = (run { try store.notes(folderId: nil) } ?? []).count
            return
        }
        let query = noteSearch.trimmingCharacters(in: .whitespaces)
        notes = (query.isEmpty ? run { try store.notes(folderId: folder) } : run { try store.searchNotes(query: query) }) ?? []
        noteCount = folder == nil && query.isEmpty ? notes.count : (run { try store.notes(folderId: nil) } ?? []).count
        if selectedNote == nil { selectedNoteID = nil }
    }

    private func reloadHabits() {
        habits = run { try store.habits(date: today, nowMs: Self.nowMs(), utcOffsetMinutes: Self.utcOffsetMinutes()) } ?? []
        shownHabits = isHabitToday ? habits
            : run { try store.habits(date: habitDay, nowMs: Self.nowMs(), utcOffsetMinutes: Self.utcOffsetMinutes()) } ?? []
        habitsLoadedAt = Date()
        if selectedHabit == nil { selectedHabitID = nil }
        updateTimedBar()
    }

    private func reloadPanel() {
        // The list may have been deleted on another device.
        guard lists.contains(where: { $0.id == panelListID }) else {
            panelListID = inboxID
            return
        }
        panelRows = (run { try store.viewOutline(view: panelListID, today: today) })?.open.filter { !$0.done } ?? []
    }

    private func reloadTasks() {
        if isSearching {
            let found = run { try store.searchTasks(query: taskSearch, limit: 100) } ?? []
            outline = Outline(
                open: found.filter { $0.completedAt == nil }.map { OutlineRow(task: $0, depth: 0, done: false, subtasks: 0, subtasksDone: 0) },
                completed: found.filter { $0.completedAt != nil }.map { OutlineRow(task: $0, depth: 0, done: true, subtasks: 0, subtasksDone: 0) }
            )
        } else if let list = selectedListID, let outline = run({ try store.viewOutlineCollapsed(view: list, today: today, collapsed: Array(collapsed)) }) {
            self.outline = outline
        } else {
            outline = Outline(open: [], completed: [])
            return
        }
        loadSelectedTaskList()
        // Deleted or moved away, possibly on another device.
        let gone = selectedTaskIDs.subtracting(selectedTasks.map(\.id))
        if !gone.isEmpty {
            selectedTaskIDs.subtract(gone)
            if let id = editingTaskID, gone.contains(id) { editingTaskID = nil }
        }
        if let id = addingSubtaskTo, !outline.open.contains(where: { $0.task.id == id }) {
            addingSubtaskTo = nil
        }
    }

    private func loadSelectedTaskList() {
        selectedSubtasks = selectedTaskID.flatMap { id in run { try store.subtasks(id: id) } } ?? []
    }

    @discardableResult
    private func run<T>(_ body: () throws -> T) -> T? {
        do {
            return try body()
        } catch {
            errorMessage = Self.describe(error)
            return nil
        }
    }

    @discardableResult
    private func runAsync<T: Sendable>(_ body: @Sendable () async throws -> T) async -> T? {
        do {
            return try await body()
        } catch {
            errorMessage = Self.describe(error)
            return nil
        }
    }

    private static func describe(_ error: Error) -> String {
        switch error as? NotError {
        case let .NotFound(detail), let .Invalid(detail), let .Internal(detail): detail
        case nil: error.localizedDescription
        }
    }
}

/// What the sidebar shows in the main column.
enum SidebarItem: Hashable {
    /// The Today view.
    case today
    /// The Upcoming view.
    case upcoming
    /// Any other view (Inbox, Someday, a smart list) or a `#tag`.
    case list(String)
    case habits
    case workouts
    /// A notes folder, or all notes for `nil`.
    case notes(String?)
}

/// Bridges Rust callbacks (background threads) onto the main actor.
private final class ModelObserver: StoreObserver, @unchecked Sendable {
    private weak var model: AppModel?

    init(model: AppModel) { self.model = model }

    func onChange() {
        Task { @MainActor [weak self] in self?.model?.reload() }
    }

    func onSyncState(state: SyncState) {
        Task { @MainActor [weak self] in self?.model?.didChangeSyncState(state) }
    }
}
