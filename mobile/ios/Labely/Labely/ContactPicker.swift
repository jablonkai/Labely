import Contacts
import ContactsUI
import LabelyKit
import UIKit

/// The system contact picker (`CNContactPickerViewController`), several contacts at a time. It
/// runs out of process and hands back only what the user picks, so the app holds no contacts
/// permission (ADR-0055). It is presented over the top view controller: wrapped in a SwiftUI
/// sheet it would present itself a second time.
@MainActor
enum ContactPicker {
    /// The picker keeps its delegate weakly; this keeps it alive while the picker is shown.
    private static var delegate: Delegate?

    static func present(onPick: @escaping @MainActor ([ContactCard]) -> Void) {
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        guard var top = scenes.flatMap(\.windows).first(where: \.isKeyWindow)?.rootViewController else { return }
        while let presented = top.presentedViewController { top = presented }
        let picker = CNContactPickerViewController()
        let d = Delegate(onPick: onPick)
        delegate = d
        picker.delegate = d
        top.present(picker, animated: true)
    }

    /// UIKit calls the picker's delegate on the main thread.
    @MainActor
    // swiftlint:disable:next unsafe_concurrency - UIKit calls it on the main thread
    private final class Delegate: NSObject, @preconcurrency CNContactPickerDelegate {
        let onPick: @MainActor ([ContactCard]) -> Void

        init(onPick: @escaping @MainActor ([ContactCard]) -> Void) {
            self.onPick = onPick
        }

        // Implementing the plural form turns on multiple selection.
        func contactPicker(_ picker: CNContactPickerViewController, didSelect contacts: [CNContact]) {
            onPick(contacts.map(ContactCard.init))
            ContactPicker.delegate = nil
        }

        func contactPickerDidCancel(_ picker: CNContactPickerViewController) {
            ContactPicker.delegate = nil
        }
    }
}
