## Native chrome — what the verbs cannot reach

Everything the app owns is a verb or an `elements` row for real `tap`; iOS's own menus are
covered in `.claude/skills/puppet/references/commands/verb-map.md`.

Keep a horizontal `drag` above y≈850: at y=852 it hits the home-indicator gesture and leaves the
app (y=845 and y=838 are safe).

### Compact width on an iPad simulator

An iPadOS 26 simulator starts in Windowed Apps mode, so the app's window resizes like a
person's: `just puppet drag` from the arc handle at the window's bottom-right corner toward its
top-left narrows it to compact width (`just puppet screenshot` shows where the handle is). Start
the drag on the handle itself. A drag that starts inside an open note in compact width is the
interactive back-swipe instead, and what it leaves on screen looks like the note being cleared.

### Hold-then-drag: `drag` cannot express it

`MoveBlock` is the block drag as a verb. When the gesture itself is under test (a long press that
then moves: lift, ghost, drop indicator), `just puppet drag` cannot send it: AXe applies
`--pre-delay` BEFORE touch-down, so the finger is already moving and the app sees a scroll
(AXe 1.8.0, pre-delay up to 1.2 s: the editor's 340 ms lift never fired). One `axe touch` per
position works, because a second `--down` at a new point IS a move:

```bash
axe touch -x 200 -y 300 --down --udid $SIM   # finger lands
sleep 0.7                                     # past the app's 340ms lift
axe touch -x 200 -y 360 --down --udid $SIM   # a move, not a second touch
axe touch -x 200 -y 420 --up   --udid $SIM   # release commits
```

The touch survives between steps, so `just puppet screenshot` between them shows each frame.
Nothing traces these touches.

### What nothing reaches

Out-of-process system UI (the "Save Password?" sheet, the Photos picker, permission dialogs) is
not in `elements`; `just puppet screenshot` shows it. Dismiss it by hand or `just puppet relaunch`
past it, and record affected stories as **Blocked (not drivable)**, not failures.
