package com.futo.notes.textfirst;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.inputmethodservice.InputMethodService;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.view.KeyEvent;
import android.view.View;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;

/**
 * {@link TestKeyboard}'s service, declared in the androidTest manifest. It runs in the test APK's own process, which
 * has none of the libraries the app APK carries (androidx, the Kotlin runtime): platform APIs only, hence Java.
 */
public class TestKeyboardService extends InputMethodService {
    static final String ACTION_TYPE = "com.futo.notes.test.KEYBOARD_TYPE";
    static final String ACTION_TYPED = "com.futo.notes.test.KEYBOARD_TYPED";
    static final String EXTRA_TEXT = "text";
    static final String EXTRA_ACTION = "imeAction";
    static final String EXTRA_REPLY_TO = "replyTo";
    static final String EXTRA_SENT = "sent";
    static final String ACTION_READ = "com.futo.notes.test.KEYBOARD_READ";
    static final String ACTION_READ_REPLY = "com.futo.notes.test.KEYBOARD_READ_REPLY";
    static final String EXTRA_CONTEXT = "context";

    private final Handler main = new Handler(Looper.getMainLooper());
    /**
     * The text before the caret as this keyboard last read it: on binding to a field and on every cursor update, as a
     * keyboard re-reads what its capitals and suggestions follow. A change the field never reports leaves it stale.
     */
    private String readContext;
    private final BroadcastReceiver commands = new BroadcastReceiver() {
        @Override public void onReceive(Context context, Intent intent) {
            String replyTo = intent.getStringExtra(EXTRA_REPLY_TO);
            if (replyTo == null) return;
            if (ACTION_READ.equals(intent.getAction())) {
                sendBroadcast(new Intent(ACTION_READ_REPLY).setPackage(replyTo).putExtra(EXTRA_CONTEXT, readContext));
                return;
            }
            String text = intent.getStringExtra(EXTRA_TEXT);
            if (text == null) return;
            int action = intent.getIntExtra(EXTRA_ACTION, EditorInfo.IME_ACTION_UNSPECIFIED);
            whenBound(action, SystemClock.uptimeMillis() + 10_000, text, replyTo);
        }
    };

    @Override public void onCreate() {
        super.onCreate();
        IntentFilter filter = new IntentFilter(ACTION_TYPE);
        filter.addAction(ACTION_READ);
        if (Build.VERSION.SDK_INT >= 33) registerReceiver(commands, filter, Context.RECEIVER_EXPORTED);
        else registerReceiver(commands, filter);
    }

    @Override public void onDestroy() {
        unregisterReceiver(commands);
        main.removeCallbacksAndMessages(null);
        super.onDestroy();
    }

    // Shown like a keyboard, so the app sees the keyboard it expects (an emulator reports a hardware keyboard).
    @Override public boolean onEvaluateInputViewShown() { return true; }

    @Override public View onCreateInputView() {
        View view = new View(this);
        view.setMinimumHeight((int) (48 * getResources().getDisplayMetrics().density));
        return view;
    }

    @Override public void onStartInput(EditorInfo attribute, boolean restarting) {
        super.onStartInput(attribute, restarting);
        readContext();
    }

    @Override public void onUpdateSelection(int oldSelStart, int oldSelEnd, int newSelStart, int newSelEnd,
            int candidatesStart, int candidatesEnd) {
        super.onUpdateSelection(oldSelStart, oldSelEnd, newSelStart, newSelEnd, candidatesStart, candidatesEnd);
        readContext();
    }

    private void readContext() {
        InputConnection connection = getCurrentInputConnection();
        CharSequence before = connection == null ? null : connection.getTextBeforeCursor(64, 0);
        readContext = before == null ? null : before.toString();
    }

    /** Waits for the field the keyboard is bound to to have [action] (a table cell's is IME_ACTION_NONE). */
    private void whenBound(int action, long deadline, String text, String replyTo) {
        EditorInfo info = getCurrentInputEditorInfo();
        if (getCurrentInputStarted() && info != null && (info.imeOptions & EditorInfo.IME_MASK_ACTION) == action) type(text, 0, replyTo);
        else if (SystemClock.uptimeMillis() > deadline) reply(replyTo, -1);
        else main.postDelayed(() -> whenBound(action, deadline, text, replyTo), 16);
    }

    /** One character a turn of the main loop, each through the connection bound now, as a keyboard sends a key. */
    private void type(String text, int at, String replyTo) {
        if (at == text.length()) { reply(replyTo, at); return; }
        InputConnection connection = getCurrentInputConnection();
        char c = text.charAt(at);
        if (connection != null) {
            if (c == '\t' || c == '\n') {
                KeyEvent down = new KeyEvent(0, 0, KeyEvent.ACTION_DOWN, c == '\t' ? KeyEvent.KEYCODE_TAB : KeyEvent.KEYCODE_ENTER, 0);
                connection.sendKeyEvent(down);
                connection.sendKeyEvent(KeyEvent.changeAction(down, KeyEvent.ACTION_UP));
            } else {
                connection.commitText(String.valueOf(c), 1);
            }
        }
        main.post(() -> type(text, at + 1, replyTo));
    }

    private void reply(String replyTo, int sent) {
        sendBroadcast(new Intent(ACTION_TYPED).setPackage(replyTo).putExtra(EXTRA_SENT, sent));
    }
}
