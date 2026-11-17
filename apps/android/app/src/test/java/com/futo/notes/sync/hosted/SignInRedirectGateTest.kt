package com.futo.notes.sync.hosted

import org.junit.Assert.assertEquals
import org.junit.Test

class SignInRedirectGateTest {
    private val first = "tech.futo.notes.dev:/sign-in?code=a&state=s"
    private val second = "tech.futo.notes.dev:/sign-in?code=b&state=t"

    @Test
    fun `a recreated activity does not hand the same redirect over twice`() {
        val delivered = mutableListOf<String>()
        val gate = SignInRedirectGate(enabled = true) { delivered.add(it) }
        gate.offer(first)

        // The activity is recreated with the same intent and its saved record.
        val recreated = SignInRedirectGate(enabled = true) { delivered.add(it) }
        recreated.handled = gate.handled
        recreated.offer(first)
        recreated.offer(second)

        assertEquals(listOf(first, second), delivered)
    }

    @Test
    fun `a build without hosted sync ignores redirects`() {
        val delivered = mutableListOf<String>()
        SignInRedirectGate(enabled = false) { delivered.add(it) }.offer(first)
        assertEquals(emptyList<String>(), delivered)
    }
}
