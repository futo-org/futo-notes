package com.futo.notes.sync.hosted

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import com.futo.notes.MainActivity

/**
 * Receives the hosted sign-in redirect from the browser and returns it to the
 * app beneath the Custom Tab. CLEAR_TOP with SINGLE_TOP pops the tab and
 * reaches the existing [MainActivity] through `onNewIntent`, or starts one
 * when the process died while the browser was open. Its own activity, like
 * the license's [com.futo.notes.license.LicenseLinkActivity], because a
 * `singleTop` MainActivity under a Custom Tab is not on top, and a filter on it
 * would stack a second MainActivity over the tab.
 */
class HostedSignInRedirectActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        startActivity(
            Intent(this, MainActivity::class.java)
                .setAction(intent.action)
                .setData(intent.data)
                .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP),
        )
        finish()
    }
}
