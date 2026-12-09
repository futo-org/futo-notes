/// WebKitGTK takes its editing keys from GtkTextView's bindings, where a bare Insert switches
/// on overwrite mode: a block caret over the next character, and typing in a text field that
/// replaces it. The app has no overwrite mode, so Insert does nothing.
pub(super) fn switch_off_overwrite_key() {
    use gtk::{ffi, gdk, glib};
    // SAFETY: called on the GTK main thread once GTK is running. The class reference is never
    // released, so the binding set it owns outlives the call.
    unsafe {
        let text_view = glib::gobject_ffi::g_type_class_ref(ffi::gtk_text_view_get_type());
        let bindings = ffi::gtk_binding_set_by_class(text_view);
        for key in [gdk::ffi::GDK_KEY_Insert, gdk::ffi::GDK_KEY_KP_Insert] {
            ffi::gtk_binding_entry_remove(bindings, key as u32, 0);
        }
    }
}
