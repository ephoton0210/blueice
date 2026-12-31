// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

import AppKit
import Combine
import SwiftUI

final class BrowserWindow: NSWindow {
    weak var pageInput: CorePageView?
    weak var chromeFocus: BrowserChromeFocus?
    private(set) var dispatchingKey: NSEvent?

    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if event.modifierFlags.intersection([.command, .option, .control]) == .command,
           event.charactersIgnoringModifiers == "=" {
            pageInput?.model?.changeZoom(increase: true)
            return true
        }
        return super.performKeyEquivalent(with: event)
    }

    override func sendEvent(_ event: NSEvent) {
        if event.type == .leftMouseDown || event.type == .rightMouseDown { chromeFocus?.keyboardFocusVisible = false }
        let focusCommand = event.type == .keyDown
            && event.modifierFlags.intersection([.command, .control, .option, .shift]) == .command
            && ["l", "f"].contains(event.charactersIgnoringModifiers?.lowercased() ?? "")
        if focusCommand {
            pageInput?.supersedeKeyboardFocus(); chromeFocus?.cancelPending()
        } else {
            if event.type == .keyDown, pageInput?.window === self,
               pageInput?.bufferWindowKey(event) == true { return }
            if event.type == .keyDown, chromeFocus?.buffer(event) == true { return }
        }
        let previous = dispatchingKey
        dispatchingKey = event.type == .keyDown ? event : nil
        defer { dispatchingKey = previous }
        if event.type == .keyDown, chromeFocus?.tab(event) == true { return }
        super.sendEvent(event)
    }
    override func close() { pageInput?.model?.clearNativeHover(); pageInput?.supersedeKeyboardFocus(); chromeFocus?.detach(); super.close() }
    override func resignKey() {
        pageInput?.model?.clearNativeHover()
        pageInput?.supersedeKeyboardFocus(); chromeFocus?.discardQueuedInput(); super.resignKey()
    }
}

struct PageViewport: NSViewRepresentable {
    @ObservedObject private var localization = BrowserLocalization.shared
    @ObservedObject var model: BrowserModel
    @EnvironmentObject var editingMenu: NativeEditingMenu

    func makeNSView(context: Context) -> CorePageView {
        let view = CorePageView()
        view.model = model
        view.editingMenu = editingMenu
        view.setAccessibilityElement(true)
        view.setAccessibilityRole(.group)
        view.setAccessibilityLabel(BrowserStrings.text("Browser page"))
        view.setAccessibilityIdentifier("page")
        return view
    }

    func updateNSView(_ view: CorePageView, context: Context) {
        view.setAccessibilityLabel(BrowserStrings.text("Browser page"))
        view.image = model.image
        view.invalidateContextMenu()
        view.invalidateSelectMenu()
        view.updatePageScroller()
        view.setAccessibilityValue(model.image.map { BrowserStrings.format("Rendered %llu × %llu, frame %llu", UInt64($0.width), UInt64($0.height), model.generation) } ?? BrowserStrings.text("No rendered page"))
        view.accessibilityTree.update(model.canInteract ? model.representation : nil, epoch: model.accessibilityEpoch,
                                      imageSize: model.cssViewportSize ?? .zero, tab: model.selected,
                                      additionalChildren: view.verticalScroller.isHidden ? [] : [view.verticalScroller])
        view.needsDisplay = true
        if view.pageFocusSerial != model.pageFocusSerial {
            view.pageFocusSerial = model.pageFocusSerial
            let serial = model.pageFocusSerial
            let addressSerial = model.addressFocusSerial
            let findSerial = model.findFocusSerial
            // SwiftUI applies its TextField FocusState after the view update.
            // Move native focus after that transaction has relinquished it.
            Task { @MainActor [weak view, weak model] in
                await Task.yield()
                guard let view, let model, model.pageFocusSerial == serial,
                      model.addressFocusSerial == addressSerial, model.findFocusSerial == findSerial else { return }
                if let navigation = (view.window as? BrowserWindow)?.chromeFocus,
                   let intent = model.chromeFocusIntent {
                    navigation.command(intent); return
                }
                view.window?.makeFirstResponder(view)
            }
        }
        // A confirmed Tab can replay input and publish the next edit. Keep
        // that work outside SwiftUI's NSViewRepresentable update transaction.
        Task { @MainActor [weak view] in
            await Task.yield()
            view?.refreshTextInput()
        }
    }
}

final class CorePageView: NSView, NSTextInputClient, NSUserInterfaceValidations {
    weak var model: BrowserModel? {
        didSet {
            if oldValue !== model {
                cancelPendingMouseGesture(); oldValue?.clearNativeHover(); pageDragging.invalidate(); pageDragging.cancelSource()
            }
            model?.nativeFileActivation = { [weak self, weak model] state in
                guard let self, let model, self.model === model, let window = self.window,
                      window.isVisible, window.isKeyWindow, window.firstResponder === self else { return }
                self.filePicker.present(state: state,model: model,window: window)
            }
            textObservation = model.map { model in
                Publishers.CombineLatest(model.$textInputState, model.$textInputBusy)
                    .receive(on: RunLoop.main).sink { [weak self] _ in
                        Task { @MainActor in self?.refreshTextInput() }
                    }
            }
        }
    }
    private var textObservation: AnyCancellable?
    private var windowObservation: AnyCancellable?
    private var hoverTracking: NSTrackingArea?
    private struct TabTransition {
        let tab: UInt64
        let epoch: UInt64
        let document: UInt64?
        let focus: UInt64?
    }
    private var tabTransition: TabTransition?
    private struct PointerTransition {
        let owner: ObjectIdentifier
        let tab: UInt64
        let epoch: UInt64
        let document: UInt64?
        let viewSize: CGSize
        let deadline: Date
    }
    private var pointerTransition: PointerTransition?
    private var pendingKeys: [NSEvent] = []
    private var entryTabEvent: NSEvent?
    private var enteringFromChrome = false
    weak var editingMenu: NativeEditingMenu?
    var image: CGImage?
    var pageFocusSerial: UInt64 = 0
    private let filePicker = BrowserFilePicker()
    private lazy var pageDragging = BrowserPageDragging(view: self)
    private var replayingDragPress = false
    lazy var accessibilityTree = PageAccessibilityTree(view: self, text: { [weak self] snapshot, epoch, node, action in
        self?.model?.accessibilityText(snapshot, epoch: epoch, node: node, action: action)
    }, acknowledge: { [weak self] snapshot, epoch in
        self?.model?.acknowledgeAccessibility(snapshot, epoch: epoch)
    }) { [weak self] snapshot, epoch, node, action in
        if action == .reveal {
            guard let self, self.model?.accessibilityReveal(snapshot, epoch: epoch, node: node) == true else { return false }
            self.window?.makeFirstResponder(self)
            return true
        }
        if let self, action == .press, node.state.fileInput, let model = self.model, let window = self.window,
           model.selected == snapshot.tabID, model.accessibilityEpoch == epoch,
           model.representation?.generation == snapshot.generation {
            self.filePicker.present(node: node,model: model,window: window)
            return true
        }
        guard let self, self.model?.accessibilityAction(snapshot, epoch: epoch, node: node, toggleSelect: action == .select || action == .deselect, focusOnly: action == .focus) == true else { return false }
        if action == .press, node.role == .comboBox, !node.state.selectList {
            self.pendingSelectPopup = (snapshot.tabID, epoch, node.id)
        }
        self.window?.makeFirstResponder(self)
        return true
    }
    private var pendingMarked: NSRange?
    private var pendingSelection: NSRange?
    private var pendingContext: TextInputContext?
    private var pendingUnmark: TextInputContext?
    private var interpretingKey: NSEvent?
    private var discardingCancelledComposition = false
    private var handledFocusExit: TextInputContext?
    private var contextMenuTask: Task<Void, Never>?
    private var activeContextMenu: (menu: NSMenu, context: PageMenuContext)?
    private var pendingSelectPopup: (tab: UInt64, epoch: UInt64, node: UInt64)?
    private var activeSelectMenu: (menu: NSMenu, context: TextInputContext, frame: UInt64, tab: UInt64)?
    private struct DocumentGesture {
        let owner: ObjectIdentifier
        let tab: UInt64
        let epoch: UInt64
        let document: UInt64
        let viewSize: CGSize
        let cssSize: CGSize
        let start: NSPoint
        let link: UInt64?
        var selectionStarted: Bool
        var dragged = false
    }
    private var documentGesture: DocumentGesture?
    private struct PendingMouseGesture {
        let owner: ObjectIdentifier
        let tab: UInt64
        let epoch: UInt64
        let document: UInt64?
        let viewSize: CGSize
        var events: [NSEvent]
    }
    private var pendingMouseGesture: PendingMouseGesture?
    private var pendingMouseObservation: AnyCancellable?
    private var scrollGeometry: (state: ViewportState, epoch: UInt64)?
    private(set) lazy var verticalScroller: NSScroller = {
        let scroller = NSScroller(frame: NSRect(x: 0, y: 0, width: 15, height: 120))
        scroller.scrollerStyle = .legacy
        scroller.autoresizingMask = [.minXMargin, .height]
        scroller.target = self
        scroller.action = #selector(scrollbarChanged(_:))
        scroller.isEnabled = true
        scroller.setAccessibilityIdentifier("page-vertical-scrollbar")
        scroller.isHidden = true
        addSubview(scroller)
        return scroller
    }()
    private var textField: TextControlState? { model?.textInputState?.document?.active == true ? nil : model?.textInputState?.focused }
    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }
    private lazy var coreUndoManager = CoreUndoManager(view: self)
    override var undoManager: UndoManager? { coreUndoManager }

    override func draw(_ dirtyRect: NSRect) {
        NSColor.white.setFill()
        bounds.fill()
        if let image {
            NSImage(cgImage: image, size: bounds.size).draw(in: bounds, from: .zero,
                operation: .copy, fraction: 1, respectFlipped: true, hints: [.interpolation: NSImageInterpolation.none])
        }
    }

    override func layout() {
        super.layout()
        if let pending = pendingMouseGesture, pending.viewSize != bounds.size { cancelPendingMouseGesture() }
        reportSize()
    }

    private func layoutPageScroller() {
        let width = NSScroller.scrollerWidth(for: verticalScroller.controlSize, scrollerStyle: verticalScroller.scrollerStyle)
        verticalScroller.frame = CGRect(x: bounds.maxX - width, y: bounds.minY, width: width, height: bounds.height)
    }

    func updatePageScroller() {
        guard let model, model.canInteract, let tab = model.selected else {
            scrollGeometry = nil
            verticalScroller.isHidden = true
            return
        }
        // The next frame can arrive just before its geometry. Keep the previous
        // position visible until the same document supplies the new one.
        if let state = model.displayState, state.frameGeneration == model.generation {
            scrollGeometry = (state, model.accessibilityEpoch)
        }
        guard let geometry = scrollGeometry, geometry.state.tabID == tab, geometry.epoch == model.accessibilityEpoch,
              let offset = geometry.state.scrollY, let maximum = geometry.state.maxScrollY, maximum > 0 else {
            verticalScroller.isHidden = true
            return
        }
        let scroller = verticalScroller
        scroller.isHidden = false
        scroller.setAccessibilityLabel(BrowserStrings.text("Vertical scroll bar"))
        scroller.knobProportion = geometry.state.cssHeight / (geometry.state.cssHeight + maximum)
        if scroller.hitPart != .knob || NSEvent.pressedMouseButtons & 1 == 0 {
            scroller.doubleValue = offset / maximum
        }
        layoutPageScroller()
    }

    @objc private func scrollbarChanged(_ scroller: NSScroller) {
        guard let model, let geometry = scrollGeometry, geometry.state.tabID == model.selected,
              geometry.epoch == model.accessibilityEpoch, let maximum = geometry.state.maxScrollY, maximum > 0 else { return }
        switch scroller.hitPart {
        case .decrementLine: model.scrollPage(by: -40 / geometry.state.zoom)
        case .incrementLine: model.scrollPage(by: 40 / geometry.state.zoom)
        case .decrementPage: model.scrollPage(by: -0.9 * geometry.state.cssHeight)
        case .incrementPage: model.scrollPage(by: 0.9 * geometry.state.cssHeight)
        default: model.scrollPage(to: scroller.doubleValue * maximum)
        }
    }
    override func viewWillMove(toWindow newWindow: NSWindow?) {
        if newWindow !== window { model?.clearNativeHover(); pageDragging.invalidate(); pageDragging.cancelSource() }
        super.viewWillMove(toWindow: newWindow)
    }
    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow(); reportSize()
        registerForDraggedTypes(BrowserPageDragging.pasteboardTypes)
        if window == nil { filePicker.cancel(); pendingSelectPopup = nil; activeSelectMenu?.menu.cancelTracking(); activeSelectMenu = nil }
        (window as? BrowserWindow)?.pageInput = self
        window?.acceptsMouseMovedEvents = true
        windowObservation = window.map { window in
            NotificationCenter.default.publisher(for: NSWindow.didUpdateNotification, object: window)
                .merge(with: NotificationCenter.default.publisher(for: NSWindow.willCloseNotification, object: window))
                .merge(with: NotificationCenter.default.publisher(for: NSControl.textDidBeginEditingNotification))
                .receive(on: RunLoop.main).sink { [weak self] notification in
                    Task { @MainActor in
                        guard let self, let owned = self.window,
                              notification.object as? NSWindow === owned ||
                              (notification.object as? NSView)?.window === owned else { return }
                        if notification.name == NSWindow.willCloseNotification { self.filePicker.cancel() }
                        if !owned.isKeyWindow || notification.name == NSWindow.willCloseNotification
                            || notification.name == NSControl.textDidBeginEditingNotification {
                            self.pendingSelectPopup = nil; self.activeSelectMenu?.menu.cancelTracking(); self.activeSelectMenu = nil
                        }
                        if !owned.isKeyWindow || owned.attachedSheet != nil || notification.name == NSWindow.willCloseNotification {
                            self.model?.clearNativeHover()
                        }
                        if owned.attachedSheet != nil || notification.name == NSWindow.willCloseNotification {
                            self.pageDragging.invalidate(); self.pageDragging.cancelSource()
                        }
                        self.replayPendingKeys()
                    }
                }
        }
    }
    override func viewDidChangeBackingProperties() { super.viewDidChangeBackingProperties(); reportSize() }
    private func reportSize() {
        guard bounds.width > 0, bounds.height > 0 else { return }
        model?.viewportChanged(bounds.size, deviceScale: convertToBacking(bounds).width / bounds.width)
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let hoverTracking { removeTrackingArea(hoverTracking) }
        let tracking = NSTrackingArea(rect: .zero,
            options: [.mouseMoved, .mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect],owner: self,userInfo: nil)
        addTrackingArea(tracking); hoverTracking = tracking
    }

    override func mouseEntered(with event: NSEvent) { mouseMoved(with: event) }
    override func mouseMoved(with event: NSEvent) {
        guard let window, event.windowNumber == window.windowNumber,
              window.isVisible, window.isKeyWindow, window.attachedSheet == nil,
              let size = model?.cssViewportSize, bounds.width > 0, bounds.height > 0 else { return }
        let point = convert(event.locationInWindow,from: nil)
        guard bounds.contains(point) else { model?.clearNativeHover(); return }
        model?.nativeHover(CGPoint(x: (point.x - bounds.minX) * size.width / bounds.width,
                                 y: (point.y - bounds.minY) * size.height / bounds.height))
    }
    override func mouseExited(with event: NSEvent) {
        guard event.windowNumber == window?.windowNumber,
              event.trackingArea == nil || event.trackingArea === hoverTracking else { return }
        model?.clearNativeHover()
    }

    override func draggingEntered(_ sender: NSDraggingInfo) -> NSDragOperation { pageDragging.entered(sender) }
    override func draggingUpdated(_ sender: NSDraggingInfo) -> NSDragOperation { pageDragging.updated(sender) }
    override func draggingExited(_ sender: NSDraggingInfo?) { if let sender { pageDragging.exited(sender) } else { pageDragging.invalidate() } }
    override func prepareForDragOperation(_ sender: NSDraggingInfo) -> Bool { pageDragging.prepare(sender) }
    override func performDragOperation(_ sender: NSDraggingInfo) -> Bool { pageDragging.perform(sender) }
    override func concludeDragOperation(_ sender: NSDraggingInfo?) { if let sender { pageDragging.exited(sender) } else { pageDragging.invalidate() } }

    override func becomeFirstResponder() -> Bool {
        let accepted = super.becomeFirstResponder()
        if accepted {
            editingMenu?.focus(self)
            if !enteringFromChrome, let event = (window as? BrowserWindow)?.dispatchingKey ?? NSApp.currentEvent,
               event.type == .keyDown, event.keyCode == 48 {
                entryTabEvent = event
                beginTabTransition(shift: event.modifierFlags.contains(.shift))
            }
            NSAccessibility.post(element: accessibilityTree.focusedElement() ?? self, notification: .focusedUIElementChanged)
        }
        return accepted
    }

    func enterFromChrome(_ event: NSEvent) -> Bool {
        guard let window, model?.ready == true, model?.selected != nil else { return false }
        enteringFromChrome = true
        let accepted = window.makeFirstResponder(self)
        enteringFromChrome = false
        guard accepted else { return false }
        entryTabEvent = event
        beginTabTransition(shift: event.modifierFlags.contains(.shift))
        return true
    }

    override func accessibilityHitTest(_ point: NSPoint) -> Any? {
        if !verticalScroller.isHidden, let window,
           verticalScroller.bounds.contains(verticalScroller.convert(window.convertPoint(fromScreen: point), from: nil)) {
            return verticalScroller.accessibilityHitTest(point) ?? verticalScroller
        }
        return accessibilityTree.hitTest(point) ?? self
    }
    override func accessibilityCustomRotors() -> [NSAccessibilityCustomRotor] { accessibilityTree.rotors }
    override var accessibilityFocusedUIElement: Any? {
        accessibilityTree.focusedElement() ?? self
    }

    override func mouseDown(with event: NSEvent) {
        cancelPendingMouseGesture()
        documentGesture = nil
        accessibilityTree.clearReadingFocus()
        if event.modifierFlags.contains(.control) { rightMouseDown(with: event); return }
        guard bounds.width > 0, bounds.height > 0, let model,
              model.canInteract, model.showsCurrentDocumentFrame else { return }
        window?.makeFirstResponder(self)
        if !replayingDragPress, pageDragging.pressed(event) { return }
        if let tab = model.selected {
            pointerTransition = PointerTransition(owner: ObjectIdentifier(model), tab: tab,
                epoch: model.accessibilityEpoch, document: model.textInputState?.document_generation,
                viewSize: bounds.size, deadline: Date().addingTimeInterval(2))
        }
        guard let size = model.cssViewportSize, let snapshot = model.representation,
              snapshot.generation == model.generation,
              model.textInputState?.frame_generation == snapshot.generation else {
            deferMouseGesture(event)
            return
        }
        tabTransition = nil; pendingKeys.removeAll(); pendingSelectPopup = nil
        let point = convert(event.locationInWindow, from: nil)
        if let window,
           let node = snapshot.nodes.reversed().first(where: {
               $0.state.fileInput && $0.state.nativeFocusable && !$0.state.disabled && !$0.occluded
                   && snapshot.viewRect(for: $0,viewport: bounds.size,image: size).contains(point)
           }) {
            filePicker.present(node: node,model: model,window: window)
            return
        }
        pendingSelectPopup = nil
        if let node = snapshot.nodes.reversed().first(where: {
               $0.role == .comboBox && $0.state.nativeFocusable && !$0.state.selectList && !$0.state.disabled && !$0.occluded
               && snapshot.viewRect(for: $0, viewport: bounds.size, image: size).contains(point)
           }) { pendingSelectPopup = (snapshot.tabID, model.accessibilityEpoch, node.id) }
        pendingMarked = nil; pendingSelection = nil; pendingContext = nil
        if let input = model.textInputState, input.document?.version == 1,
           !snapshot.containsNativeControl(at: point,viewport: bounds.size,image: size) {
            let link = snapshot.link(at: point, viewport: bounds.size, image: size)
            let selectionStarted = link == nil || event.clickCount != 1
                || (input.document?.selection.length ?? 0) > 0
                || !event.modifierFlags.intersection([.shift, .command, .option]).isEmpty
            documentGesture = DocumentGesture(owner: ObjectIdentifier(model), tab: snapshot.tabID, epoch: model.accessibilityEpoch,
                document: input.document_generation, viewSize: bounds.size, cssSize: size, start: point,
                link: link, selectionStarted: selectionStarted)
            if selectionStarted {
                model.textInput(.documentPointer(point.x * size.width / bounds.width, point.y * size.height / bounds.height,
                    event.modifierFlags.contains(.shift), UInt8(min(3, max(1, event.clickCount)))))
            }
            return
        }
        model.focusPage(x: point.x * size.width / bounds.width,
                         y: point.y * size.height / bounds.height,
                         extend: event.modifierFlags.contains(.shift), clickCount: event.clickCount, toggleSelect: event.modifierFlags.contains(.command))
    }

    private func deferMouseGesture(_ event: NSEvent) {
        guard let model, let tab = model.selected else { return }
        pendingMouseGesture = PendingMouseGesture(owner: ObjectIdentifier(model), tab: tab, epoch: model.accessibilityEpoch,
            document: model.textInputState?.document_generation, viewSize: bounds.size, events: [event])
        pendingMouseObservation = model.$textInputState.combineLatest(model.$representation, model.$displayState)
            .receive(on: RunLoop.main).sink { [weak self] _ in
                Task { @MainActor in self?.replayPendingMouseGesture() }
            }
        model.requestPointerMetadata()
    }

    private func replayPendingMouseGesture() {
        guard let pending = pendingMouseGesture else { return }
        guard let model, model.canInteract, model.showsCurrentDocumentFrame,
              pending.owner == ObjectIdentifier(model), model.selected == pending.tab,
              model.accessibilityEpoch == pending.epoch,
              bounds.size == pending.viewSize, window?.firstResponder === self else {
            cancelPendingMouseGesture(); return
        }
        guard let input = model.textInputState, model.cssViewportSize != nil,
              let snapshot = model.representation, snapshot.tabID == pending.tab,
              snapshot.generation == model.generation, input.frame_generation == snapshot.generation else { return }
        cancelPendingMouseGesture()
        if let document = pending.document, input.document_generation != document { return }
        for event in pending.events {
            switch event.type {
            case .leftMouseDown: mouseDown(with: event)
            case .leftMouseDragged: mouseDragged(with: event)
            case .leftMouseUp: mouseUp(with: event)
            case .keyDown: keyDown(with: event)
            default: break
            }
        }
    }

    private func cancelPendingMouseGesture() {
        pendingMouseObservation = nil
        pendingMouseGesture = nil
    }

    private func bufferMouseEvent(_ event: NSEvent) -> Bool {
        guard var pending = pendingMouseGesture else { return false }
        if event.type == .leftMouseDragged, pending.events.last?.type == .leftMouseDragged { pending.events.removeLast() }
        if pending.events.count < 64 { pending.events.append(event) }
        pendingMouseGesture = pending
        return true
    }

    override func rightMouseDown(with event: NSEvent) {
        presentContextMenu(at: convert(event.locationInWindow, from: nil))
    }

    private func presentContextMenu(at point: NSPoint) {
        guard let size = model?.cssViewportSize, bounds.contains(point), bounds.width > 0, bounds.height > 0 else { return }
        contextMenuTask?.cancel()
        let x = point.x * size.width / bounds.width
        let y = point.y * size.height / bounds.height
        contextMenuTask = Task { @MainActor [weak self] in
            guard let self, let model = self.model, let window = self.window,
                  let state = await model.requestContextMenu(x: x, y: y), !Task.isCancelled,
                  self.window === window, window.isKeyWindow, model.contextMenuIsCurrent(state.context) else { return }
            window.makeFirstResponder(self)
            let menu = self.makeContextMenu(state)
            self.activeContextMenu = (menu, state.context)
            menu.popUp(positioning: nil, at: point, in: self)
            self.activeContextMenu = nil
        }
    }

    func invalidateContextMenu() {
        if let activeContextMenu, model?.contextMenuIsCurrent(activeContextMenu.context) != true {
            activeContextMenu.menu.cancelTracking()
            self.activeContextMenu = nil
        }
    }

    func selectMenuIsCurrent(_ state: TextInputState) -> Bool {
        guard let model, let current = model.textInputState else { return false }
        return model.selected == state.tab_id && current.context == state.context
            && current.frame_generation == state.frame_generation && model.generation == state.frame_generation
            && current.select?.node_id == state.select?.node_id
    }

    func invalidateSelectMenu() {
        if let active = activeSelectMenu,
           model?.selected != active.tab || model?.textInputState?.context != active.context
            || model?.generation != active.frame {
            active.menu.cancelTracking(); activeSelectMenu = nil
        }
    }

    func makeSelectMenu(_ state: TextInputState) -> NSMenu {
        let menu = NSMenu(title: BrowserStrings.text("Page options")); menu.autoenablesItems = false
        guard let select = state.select, select.popup else { return menu }
        var previousGroup: String?
        for choice in select.options {
            if choice.group != previousGroup {
                if let group = choice.group {
                    let heading = NSMenuItem(title: group, action: nil, keyEquivalent: ""); heading.isEnabled = false
                    menu.addItem(heading)
                }
                previousGroup = choice.group
            }
            let item = PageMenuItem(title: choice.label) { [weak self] in
                guard let self, self.selectMenuIsCurrent(state) else { return }
                self.model?.textInput(.selectOption(choice.node_id, state.frame_generation, false, false))
            }
            item.identifier = NSUserInterfaceItemIdentifier("page-option-\(choice.node_id)")
            item.isEnabled = !choice.disabled; item.state = choice.selected ? .on : .off
            item.indentationLevel = choice.group == nil ? 0 : 1; menu.addItem(item)
        }
        if select.limited {
            let notice = NSMenuItem(title: BrowserStrings.text("More choices available with the keyboard"), action: nil, keyEquivalent: "")
            notice.isEnabled = false; menu.addItem(notice)
        }
        return menu
    }

    private func presentSelectMenu(_ state: TextInputState) {
        guard let select = state.select, select.popup, let window, window.isKeyWindow,
              let size = model?.cssViewportSize, selectMenuIsCurrent(state) else { return }
        let menu = makeSelectMenu(state)
        let rect = state.viewRect(select.bounds, viewport: bounds.size, image: size)
        guard rect.intersects(bounds) else { return }
        activeSelectMenu = (menu, state.context, state.frame_generation, state.tab_id)
        let selected = menu.items.first { $0.state == .on }
        menu.popUp(positioning: selected, at: CGPoint(x: rect.minX, y: rect.maxY), in: self)
        activeSelectMenu = nil
    }

    func makeContextMenu(_ state: PageContextMenu) -> NSMenu {
        let menu = NSMenu(title: BrowserStrings.text("Page context menu"))
        menu.autoenablesItems = false
        func item(_ title: String, enabled: Bool = true, _ action: @escaping (BrowserModel) -> Void) {
            let item = PageMenuItem(title: BrowserStrings.text(title)) { [weak self] in
                guard let model = self?.model, model.contextMenuIsCurrent(state.context) else { return }
                action(model)
            }
            item.isEnabled = enabled
            item.identifier = NSUserInterfaceItemIdentifier("page-menu-" + title)
            menu.addItem(item)
        }
        if state.linkURL != nil {
            item("Open Link") { model in Task { await model.performContextLink(state.context, action: .open) } }
            item("Open Link in New Tab") { model in Task { await model.performContextLink(state.context, action: .newTab) } }
            item("Copy Link Address") { model in Task { await model.performContextLink(state.context, action: .copy) } }
            if model?.windowManager != nil {
                item("Download Linked File") { model in Task { await model.performContextLink(state.context, action: .copy, download: true) } }
            }
            menu.addItem(.separator())
        }
        if let document = state.document {
            item("Copy", enabled: document.active && document.selection.length > 0) { $0.copySelection() }
            item("Select All", enabled: document.text_length > 0) { $0.textInput(.documentSelectAll) }
            if document.limited { item("Some document text is unavailable", enabled: false) { _ in } }
            menu.addItem(.separator())
        } else if let field = state.input?.focused {
            item("Undo", enabled: field.can_undo == true) { $0.textInput(.undo) }
            item("Redo", enabled: field.can_redo == true) { $0.textInput(.redo) }
            if field.undo_limited == true { item("Earlier edits may be unavailable", enabled: false) { _ in } }
            let copy = !field.protected && field.selection.length > 0
            item("Cut", enabled: copy && field.writable) { $0.copySelection(cut: true) }
            item("Copy", enabled: copy) { $0.copySelection() }
            // Read the clipboard only after this explicit native action.
            item("Paste", enabled: field.writable) { $0.pasteClipboard() }
            item("Select All", enabled: field.text_length > 0) { $0.textInput(.selectAll) }
            menu.addItem(.separator())
        }
        item("Back", enabled: model?.history.back == true) { $0.action(.unit("GoBack"), tab: state.context.tabID) }
        item("Forward", enabled: model?.history.forward == true) { $0.action(.unit("GoForward"), tab: state.context.tabID) }
        item("Reload", enabled: model?.tabs.first(where: { $0.id == state.context.tabID })?.url != nil) { $0.reload() }
        item("Find in Page…") { $0.showFind() }
        return menu
    }

    override func accessibilityPerformShowMenu() -> Bool {
        guard let state = model?.textInputState, let field = state.focused, let size = model?.cssViewportSize else { return false }
        let rect = state.viewRect(field.bounds, viewport: bounds.size, image: size)
        presentContextMenu(at: CGPoint(x: rect.midX, y: rect.midY))
        return true
    }

    override func mouseDragged(with event: NSEvent) {
        if pageDragging.dragged(event) { documentGesture = nil; return }
        if bufferMouseEvent(event) { return }
        guard let size = model?.cssViewportSize, bounds.width > 0, bounds.height > 0 else { return }
        let point = convert(event.locationInWindow, from: nil)
        if var gesture = documentGesture {
            guard documentGestureIsCurrent(gesture), documentGestureHasOriginalGeometry(gesture) else { return }
            gesture.dragged = gesture.dragged || hypot(point.x - gesture.start.x, point.y - gesture.start.y) > 3
            if gesture.dragged { startDocumentSelection(&gesture) }
            documentGesture = gesture
            if gesture.dragged { model?.textInput(.documentPointer(point.x * size.width / bounds.width, point.y * size.height / bounds.height, true, 1)) }
            return
        }
        model?.textInput(.pointer(point.x * size.width / bounds.width,
                                  point.y * size.height / bounds.height, true, 1))
    }

    private func documentGestureIsCurrent(_ gesture: DocumentGesture) -> Bool {
        guard let model else { return false }
        return model.canInteract && ObjectIdentifier(model) == gesture.owner && model.selected == gesture.tab
            && model.accessibilityEpoch == gesture.epoch && model.textInputState?.document_generation == gesture.document
            && bounds.size == gesture.viewSize
    }

    private func documentGestureHasOriginalGeometry(_ gesture: DocumentGesture) -> Bool {
        // A selection frame can temporarily suspend display-state reads.
        model?.cssViewportSize == nil || model?.cssViewportSize == gesture.cssSize
    }

    private func startDocumentSelection(_ gesture: inout DocumentGesture) {
        guard !gesture.selectionStarted else { return }
        gesture.selectionStarted = true
        model?.textInput(.documentPointer(gesture.start.x * gesture.cssSize.width / gesture.viewSize.width,
                                         gesture.start.y * gesture.cssSize.height / gesture.viewSize.height, false, 1))
    }

    override func mouseUp(with event: NSEvent) {
        if let press = pageDragging.released() {
            replayingDragPress = true; mouseDown(with: press); replayingDragPress = false
        }
        if bufferMouseEvent(event) { return }
        guard var gesture = documentGesture else { return }
        documentGesture = nil
        guard documentGestureIsCurrent(gesture) else { return }
        let point = convert(event.locationInWindow, from: nil)
        let x = point.x * gesture.cssSize.width / gesture.viewSize.width
        let y = point.y * gesture.cssSize.height / gesture.viewSize.height
        if gesture.dragged || hypot(point.x - gesture.start.x, point.y - gesture.start.y) > 3 {
            guard documentGestureHasOriginalGeometry(gesture) else { return }
            startDocumentSelection(&gesture)
            model?.textInput(.documentPointer(x, y, true, 1))
            return
        }
        guard bounds.contains(point), window?.isKeyWindow == true, window?.firstResponder === self else { return }
        model?.queueDocumentClick(x: x, y: y, cssSize: gesture.cssSize, tab: gesture.tab,
                                  epoch: gesture.epoch, document: gesture.document, link: gesture.link)
    }


    override func scrollWheel(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        if let model, let snapshot = model.representation, let size = model.cssViewportSize,
           snapshot.nodes.contains(where: { $0.state.selectList && $0.state.nativeFocusable && !$0.state.disabled && !$0.occluded
               && snapshot.viewRect(for: $0, viewport: bounds.size, image: size).contains(point) }),
           event.scrollingDeltaY != 0, bounds.width > 0, bounds.height > 0 {
            model.textInput(.selectScroll(point.x * size.width / bounds.width, point.y * size.height / bounds.height,
                event.scrollingDeltaY > 0 ? -1 : 1)); return
        }
        let zoom = model?.displayState?.zoom ?? 1
        model?.scrollPage(by: -event.scrollingDeltaY * (event.hasPreciseScrollingDeltas ? 1 : 20) / zoom)
    }

    override func keyDown(with event: NSEvent) {
        let previousKey = interpretingKey
        interpretingKey = event
        defer { interpretingKey = previousKey }
        if isPageInputKey(event), pendingMouseGesture != nil, bufferMouseEvent(event) { return }
        if pointerTransition != nil, isPageInputKey(event) {
            replayPendingKeys()
            if pointerTransition != nil { if pendingKeys.count < 512 { pendingKeys.append(event) }; return }
        }
        accessibilityTree.clearReadingFocus()
        if event.keyCode == 109, event.modifierFlags.intersection([.command, .control, .option, .shift]) == .shift,
           accessibilityPerformShowMenu() { return }
        if entryTabEvent === event { entryTabEvent = nil; return }
        entryTabEvent = nil
        if tabTransition != nil { if pendingKeys.count < 512 { pendingKeys.append(event) }; return }
        if let state = model?.textInputState, state.document?.active != true, let select = state.select,
           event.modifierFlags.intersection([.command, .control, .option]) == .command {
            let key: PageKey? = [123: .left, 124: .right, 125: .down, 126: .up, 115: .home, 119: .end, 116: .pageUp, 121: .pageDown, 49: .space][Int(event.keyCode)]
            if let key, select.multiple {
                model?.textInput(.selectKey(key, event.modifierFlags.contains(.shift), true)); return
            }
            if event.charactersIgnoringModifiers?.lowercased() == "a", select.multiple { model?.textInput(.selectAll); return }
        }
        if event.keyCode == 53, hasMarkedText(),
           event.modifierFlags.intersection([.command, .control, .option]).isEmpty {
            cancelMarkedText()
            // End the system IME buffer without adopting the phonetic suffix
            // through callbacks made while discarding it.
            discardingCancelledComposition = true
            inputContext?.discardMarkedText()
            discardingCancelledComposition = false
            return
        }
        if !hasMarkedText(), event.modifierFlags.intersection([.command, .control, .option]).isEmpty {
            let key: PageKey?
            switch event.keyCode {
            case 48: key = .tab
            case 36, 76: key = .enter
            case 49: key = .space
            case 123: key = .left
            case 124: key = .right
            case 125: key = .down
            case 126: key = .up
            case 115: key = .home
            case 119: key = .end
            case 116: key = .pageUp
            case 121: key = .pageDown
            default: key = event.charactersIgnoringModifiers == " " ? .space : nil
            }
            if let key {
                if key == .enter || key == .space, let state = model?.textInputState, state.document?.active != true, state.select?.popup == true {
                    presentSelectMenu(state); return
                }
                if key == .enter || key == .space, let model, model.textInputState?.document?.active != true, let window,
                   let node = model.representation?.nodes.first(where: { $0.state.fileInput && $0.state.focused && !$0.state.disabled }) {
                    filePicker.present(node: node,model: model,window: window)
                    return
                }
                if key == .tab { beginTabTransition(shift: event.modifierFlags.contains(.shift)) }
                else { model?.textInput(.key(key, event.modifierFlags.contains(.shift))) }
                return
            }
        }
        if !performKeyEquivalent(with: event), inputContext?.handleEvent(event) != true { interpretKeyEvents([event]) }
    }

    func bufferWindowKey(_ event: NSEvent) -> Bool {
        guard model?.ready == true else { supersedeKeyboardFocus(); return false }
        if isPageInputKey(event), pendingMouseGesture != nil { return bufferMouseEvent(event) }
        if pointerTransition != nil { replayPendingKeys() }
        if tabTransition == nil && !isPageInputKey(event) { return false }
        guard tabTransition != nil || pointerTransition != nil else { return false }
        if pendingKeys.count < 512 { pendingKeys.append(event) }
        return true
    }
    func supersedeKeyboardFocus() {
        tabTransition = nil; pointerTransition = nil; entryTabEvent = nil; pendingKeys.removeAll()
        cancelPendingMouseGesture()
    }
    private func isPageInputKey(_ event: NSEvent) -> Bool {
        !event.modifierFlags.contains(.command)
            || ["a", "c", "x", "v", "z"].contains(event.charactersIgnoringModifiers?.lowercased() ?? "")
            || [51, 117, 123, 124, 125, 126, 115, 119].contains(Int(event.keyCode))
    }
    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if tabTransition != nil, event.modifierFlags.intersection([.command, .option, .control]) == .command,
           ["a", "c", "x", "v", "z"].contains(event.charactersIgnoringModifiers?.lowercased() ?? "") {
            if pendingKeys.count < 512 { pendingKeys.append(event) }; return true
        }
        guard event.modifierFlags.intersection([.command, .option, .control]) == .command,
              window?.firstResponder === self,
              model?.textInputState?.focused != nil || model?.textInputState?.document != nil else { return false }
        switch event.charactersIgnoringModifiers?.lowercased() {
        case "a": selectAll(nil)
        case "c": copy(nil)
        case "x": cut(nil)
        case "v": paste(nil)
        case "z":
            guard !hasMarkedText() else { return false }
            if event.modifierFlags.contains(.shift) { redo(nil) } else { undo(nil) }
        default: return false
        }
        return true
    }

    func refreshTextInput() {
        filePicker.invalidateIfNeeded()
        invalidateSelectMenu()
        if let pending = pendingSelectPopup, let model, !model.textInputBusy {
            if model.selected != pending.tab || model.accessibilityEpoch != pending.epoch { pendingSelectPopup = nil }
            else if let state = model.textInputState, state.select?.node_id == pending.node {
                pendingSelectPopup = nil
                Task { @MainActor [weak self] in self?.presentSelectMenu(state) }
            }
        }
        let context = model?.textInputState?.context
        if let state = model?.textInputState, state.focus_exit != nil,
           handledFocusExit != state.context, window?.firstResponder === self {
            handledFocusExit = state.context
            Task { @MainActor [weak self, weak model] in
                await Task.yield()
                guard let self, model?.textInputState?.context == state.context,
                      self.window?.firstResponder === self else { return }
                if let direction = state.focus_exit,
                   (self.window as? BrowserWindow)?.chromeFocus?.leavePage(direction) == true { return }
                model?.requestAddressFocus()
            }
        }
        if pendingContext != context || model?.textInputBusy != true {
            pendingMarked = nil; pendingSelection = nil; pendingContext = nil
        }
        if pendingUnmark != context || model?.textInputBusy != true { pendingUnmark = nil }
        if window?.firstResponder === self { inputContext?.invalidateCharacterCoordinates() }
        replayPendingKeys()
    }

    private func beginTabTransition(shift: Bool) {
        guard let model, model.canInteract, let tab = model.selected else { return }
        tabTransition = TabTransition(tab: tab, epoch: model.accessibilityEpoch,
            document: model.textInputState?.document_generation, focus: model.textInputState?.focus_generation)
        model.textInput(.key(.tab, shift))
    }

    private func replayPendingKeys() {
        if let transition = pointerTransition {
            guard let model, model.canInteract, ObjectIdentifier(model) == transition.owner,
                  model.selected == transition.tab, model.accessibilityEpoch == transition.epoch,
                  bounds.size == transition.viewSize, window?.firstResponder === self,
                  Date() < transition.deadline else {
                pointerTransition = nil; pendingKeys.removeAll(); return
            }
            guard pendingMouseGesture == nil, !model.textInputBusy, let state = model.textInputState,
                  state.frame_generation == model.generation else { return }
            guard transition.document == nil || state.document_generation == transition.document else {
                pointerTransition = nil; pendingKeys.removeAll(); return
            }
            pointerTransition = nil
            let keys = pendingKeys; pendingKeys.removeAll()
            for event in keys {
                guard window?.firstResponder === self else { return }
                keyDown(with: event)
            }
            return
        }
        guard let transition = tabTransition else { return }
        guard let model, model.canInteract, model.selected == transition.tab, model.accessibilityEpoch == transition.epoch else {
            tabTransition = nil; pendingKeys.removeAll(); return
        }
        guard !model.textInputBusy else { return }
        guard let state = model.textInputState,
              transition.focus == nil || state.focus_generation != transition.focus else {
            // A rejected or unavailable Tab must not trap future native keys.
            tabTransition = nil; pendingKeys.removeAll(); return
        }
        guard transition.document == nil || transition.document == state.document_generation else {
            tabTransition = nil; pendingKeys.removeAll(); return
        }
        if state.focus_exit != nil {
            guard let window, window.isKeyWindow, let responder = window.firstResponder,
                  responder !== self,
                  (window as? BrowserWindow)?.chromeFocus?.isSettled == true
                    || responder is NSTextView || responder is NSTextField else { return }
            tabTransition = nil
            let keys = pendingKeys; pendingKeys.removeAll()
            for event in keys {
                guard window.isKeyWindow, window.attachedSheet == nil,
                      (window as? BrowserWindow)?.chromeFocus?.acceptsInput != false,
                      model.selected == transition.tab, model.accessibilityEpoch == transition.epoch else { return }
                window.sendEvent(event)
            }
        } else {
            if let window, window.firstResponder !== self { tabTransition = nil; pendingKeys.removeAll(); return }
            tabTransition = nil
            let keys = pendingKeys; pendingKeys.removeAll()
            for event in keys { keyDown(with: event) }
        }
    }

    func insertText(_ string: Any, replacementRange: NSRange) {
        guard !discardingCancelledComposition else { return }
        guard model?.textInputState?.document?.active != true else { return }
        if model?.textInputState?.select != nil {
            let text = (string as? NSAttributedString)?.string ?? (string as? String ?? "")
            model?.textInput(.replace(text, nil)); return
        }
        let text = (string as? NSAttributedString)?.string ?? (string as? String ?? "")
        guard text.utf16.count <= 65_536,
              replacementRange.location == NSNotFound || TextRange.replacement(replacementRange) != nil else { return }
        pendingMarked = nil; pendingSelection = nil; pendingContext = nil
        pendingUnmark = model?.textInputState?.context
        model?.textInput(.replace(text, TextRange.replacement(replacementRange)))
    }
    override func doCommand(by selector: Selector) {
        let name = NSStringFromSelector(selector)
        if model?.textInputState?.document?.active == true {
            if name == "cancelOperation:" { model?.textInput(.key(.escape, false)); return }
            if name.hasPrefix("delete") || name.hasPrefix("insert") && name != "insertTab:" && name != "insertBacktab:" { return }
        }
        let extend = name.contains("AndModifySelection")
        let movement: TextMovement?
        switch name.replacingOccurrences(of: "AndModifySelection", with: "") {
        case "moveLeft:", "moveBackward:": movement = .backward
        case "moveRight:", "moveForward:": movement = .forward
        case "moveWordLeft:", "moveWordBackward:": movement = .wordBackward
        case "moveWordRight:", "moveWordForward:": movement = .wordForward
        case "moveToBeginningOfDocument:": movement = .beginning
        case "moveToEndOfDocument:": movement = .end
        case "moveToBeginningOfLine:", "moveToLeftEndOfLine:": movement = .lineBeginning
        case "moveToEndOfLine:", "moveToRightEndOfLine:": movement = .lineEnd
        case "moveUp:": movement = .up
        case "moveDown:": movement = .down
        default: movement = nil
        }
        if let movement { model?.textInput(.move(movement, extend)); return }
        switch name {
        case "deleteBackward:": model?.textInput(.delete(false))
        case "deleteForward:": model?.textInput(.delete(true))
        case "deleteWordBackward:": model?.textInput(.move(.wordBackward, true)); model?.textInput(.delete(false))
        case "deleteWordForward:": model?.textInput(.move(.wordForward, true)); model?.textInput(.delete(true))
        case "deleteToBeginningOfLine:": model?.textInput(.move(.lineBeginning, true)); model?.textInput(.delete(false))
        case "deleteToEndOfLine:": model?.textInput(.move(.lineEnd, true)); model?.textInput(.delete(true))
        case "insertNewline:", "insertLineBreak:": insertText("\n", replacementRange: NSRange(location: NSNotFound, length: 0))
        case "insertTab:": beginTabTransition(shift: false)
        case "insertBacktab:": beginTabTransition(shift: true)
        case "cancelOperation:": cancelMarkedText()
        case "selectAll:": selectAll(nil)
        default: break
        }
    }
    func setMarkedText(_ string: Any, selectedRange: NSRange, replacementRange: NSRange) {
        guard !discardingCancelledComposition else { return }
        guard model?.textInputState?.document?.active != true else { return }
        let text = (string as? NSAttributedString)?.string ?? (string as? String ?? "")
        guard text.utf16.count <= 65_536, let selection = TextRange.replacement(selectedRange),
              selection.valid(length: UInt32(text.utf16.count)),
              replacementRange.location == NSNotFound || TextRange.replacement(replacementRange) != nil else { return }
        let replacing = TextRange.replacement(replacementRange)?.nsRange ?? (hasMarkedText() ? markedRange() : self.selectedRange())
        guard replacing.location != NSNotFound else { return }
        pendingMarked = NSRange(location: replacing.location, length: text.utf16.count)
        pendingUnmark = nil
        pendingSelection = NSRange(location: replacing.location + selectedRange.location, length: selectedRange.length)
        pendingContext = model?.textInputState?.context
        model?.textInput(.compose(text, selection, TextRange.replacement(replacementRange)))
    }
    func unmarkText() {
        guard !discardingCancelledComposition else { return }
        guard model?.textInputState?.document?.active != true else { return }
        let key = interpretingKey ?? (window as? BrowserWindow)?.dispatchingKey
        if key?.type == .keyDown, key?.keyCode == 53,
           key?.modifierFlags.intersection([.command, .control, .option]).isEmpty == true {
            cancelMarkedText()
            return
        }
        pendingUnmark = model?.textInputState?.context
        model?.textInput(.finishComposition); pendingMarked = nil; pendingSelection = nil
    }
    private func cancelMarkedText() {
        pendingUnmark = model?.textInputState?.context
        model?.textInput(.cancelComposition)
        pendingMarked = nil; pendingSelection = nil; pendingContext = nil
    }
    func hasMarkedText() -> Bool { markedRange().location != NSNotFound }
    func markedRange() -> NSRange {
        if model?.textInputState?.document?.active == true { return NSRange(location: NSNotFound, length: 0) }
        refreshPendingContext()
        if pendingUnmark != nil { return NSRange(location: NSNotFound, length: 0) }
        return pendingMarked ?? model?.textInputState?.focused?.marked?.nsRange ?? NSRange(location: NSNotFound, length: 0)
    }
    func selectedRange() -> NSRange {
        if let document = model?.textInputState?.document, document.active { return document.selection.nsRange }
        refreshPendingContext()
        return pendingSelection ?? model?.textInputState?.focused?.selection.nsRange ?? NSRange(location: NSNotFound, length: 0)
    }
    private func refreshPendingContext() {
        if pendingContext != model?.textInputState?.context || model?.textInputBusy != true {
            pendingMarked = nil; pendingSelection = nil; pendingContext = nil
        }
        if pendingUnmark != model?.textInputState?.context || model?.textInputBusy != true { pendingUnmark = nil }
    }
    func validAttributesForMarkedText() -> [NSAttributedString.Key] { [] }
    func attributedSubstring(forProposedRange range: NSRange, actualRange: NSRangePointer?) -> NSAttributedString? {
        actualRange?.pointee = NSRange(location: NSNotFound, length: 0)
        guard let field = textField, !field.protected, let text = field.text,
              let checked = TextRange.replacement(range), checked.valid(length: field.text_length) else { return nil }
        let value = text as NSString
        let expanded = value.rangeOfComposedCharacterSequences(for: checked.nsRange)
        actualRange?.pointee = expanded
        return NSAttributedString(string: value.substring(with: expanded))
    }
    func characterIndex(for point: NSPoint) -> Int {
        guard let state = model?.textInputState, let field = textField, let window, let size = model?.cssViewportSize else { return NSNotFound }
        let local = convert(window.convertPoint(fromScreen: point), from: nil)
        guard state.viewRect(field.bounds, viewport: bounds.size, image: size).contains(local) else { return NSNotFound }
        return field.carets.min {
            func distance(_ caret: TextControlState.Caret) -> Double {
                let rect = state.viewRect(caret.bounds, viewport: bounds.size, image: size)
                return hypot(rect.midX - local.x, rect.midY - local.y)
            }
            return distance($0) < distance($1)
        }.map { Int($0.offset) } ?? NSNotFound
    }
    func firstRect(forCharacterRange range: NSRange, actualRange: NSRangePointer?) -> NSRect {
        actualRange?.pointee = NSRange(location: NSNotFound, length: 0)
        refreshPendingContext()
        guard let state = model?.textInputState, let field = textField, let window, let size = model?.cssViewportSize,
              range.location != NSNotFound, range.location >= 0 else { return .zero }
        let pending = pendingMarked.map { range.location >= $0.location && range.location <= NSMaxRange($0) } ?? false
        guard range.location <= Int(field.text_length) || pending else { return .zero }
        let caret = range.location <= Int(field.text_length) ? field.carets.last { Int($0.offset) <= range.location } : nil
        let rect = state.viewRect(caret?.bounds ?? field.caret, viewport: bounds.size,
                                  image: size)
        actualRange?.pointee = NSRange(location: Int(caret?.offset ?? field.selection.location), length: 0)
        return window.convertToScreen(convert(rect, to: nil))
    }

    override func selectAll(_ sender: Any?) { model?.textInput(.selectAll) }
    @objc func copy(_ sender: Any?) {
        model?.copySelection()
    }
    @objc func cut(_ sender: Any?) {
        model?.copySelection(cut: true)
    }
    @objc func paste(_ sender: Any?) {
        model?.pasteClipboard()
    }
    @objc func undo(_ sender: Any?) { coreUndoManager.undo() }
    @objc func redo(_ sender: Any?) { coreUndoManager.redo() }
    func validateUserInterfaceItem(_ item: NSValidatedUserInterfaceItem) -> Bool {
        switch item.action?.description {
        case "undo:": return coreUndoManager.canUndo
        case "redo:": return coreUndoManager.canRedo
        case "copy:": return model?.textInputBusy == true || model?.textInputState?.document.map { $0.active && $0.selection.length > 0 } == true || textField.map { !$0.protected && $0.selection.length > 0 } == true
        case "cut:": return model?.textInputState?.document?.active != true && textField.map { !$0.protected && $0.writable && $0.selection.length > 0 } == true
        case "paste:": return model?.textInputState?.document?.active != true && textField?.writable == true
        case "selectAll:": return model?.textInputState?.document.map { $0.text_length > 0 } == true || textField.map { $0.text_length > 0 } == true || model?.textInputState?.select?.multiple == true
        default: return model?.ready == true
        }
    }

    override func resignFirstResponder() -> Bool {
        if hasMarkedText() { unmarkText() }
        editingMenu?.focus(nil)
        return super.resignFirstResponder()
    }
}

@MainActor
private final class CoreUndoManager: UndoManager {
    private weak var view: CorePageView?
    init(view: CorePageView) { self.view = view; super.init(); disableUndoRegistration() }
    private var field: TextControlState? { view?.model?.textInputState?.focused }
    private var editable: Bool { view?.model?.ready == true && view?.model?.textInputState?.document?.active != true && field?.writable == true && view?.hasMarkedText() == false }
    override var canUndo: Bool { editable && (field?.can_undo == true || view?.model?.textInputBusy == true) }
    override var canRedo: Bool { editable && (field?.can_redo == true || view?.model?.textInputBusy == true) }
    override func undo() { if canUndo { view?.model?.textInput(.undo) } }
    override func redo() { if canRedo { view?.model?.textInput(.redo) } }
}

@MainActor
private final class PageMenuItem: NSMenuItem {
    private let run: () -> Void
    init(title: String, run: @escaping () -> Void) {
        self.run = run
        super.init(title: title, action: #selector(runMenuAction), keyEquivalent: "")
        target = self
    }
    required init(coder: NSCoder) { fatalError("Page menu items are created by the core menu adapter") }
    @objc private func runMenuAction() { run() }
}
