package org.rustreader.app;

import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.Rect;
import android.text.Layout;
import android.view.*;
import java.text.BreakIterator;

// Selection offsets are local to the current text block, just like StaticLayout.
final class PassageSelection {
  private final ReadingPage view;
  private final float radius;
  private final Paint fill = new Paint(Paint.ANTI_ALIAS_FLAG),
      handle = new Paint(Paint.ANTI_ALIAS_FLAG);
  private final Path path = new Path();
  private ActionMode mode;
  private int from, to, pin = -1;
  private float downX, downY;
  private final Runnable longPress = this::begin;

  PassageSelection(ReadingPage view) {
    this.view = view;
    radius = 5 * view.getResources().getDisplayMetrics().density;
    fill.setColor(0x6683a9dc);
    handle.setColor(0xff5178a8);
  }

  void end() {
    view.removeCallbacks(longPress);
    if (mode != null) mode.finish();
    pin = -1;
  }

  boolean touch(MotionEvent e) {
    int action = e.getActionMasked();
    if (action == MotionEvent.ACTION_DOWN) {
      downX = e.getX();
      downY = e.getY();
      pin = -1;
      if (mode == null) {
        if (view.selectableOffset(downX, downY, false) >= 0)
          view.postDelayed(longPress, ViewConfiguration.getLongPressTimeout());
      } else {
        Rect left = view.cursorRect(from), right = view.cursorRect(to);
        float dl = distance(left, downX, downY), dr = distance(right, downX, downY);
        if (Math.min(dl, dr) < radius * 5) pin = dl < dr ? to : from;
      }
      return mode != null;
    }
    if (action == MotionEvent.ACTION_MOVE) {
      if (Math.hypot(e.getX() - downX, e.getY() - downY)
          > ViewConfiguration.get(view.getContext()).getScaledTouchSlop())
        view.removeCallbacks(longPress);
      if (mode == null) return false;
      if (pin >= 0
          && Math.hypot(e.getX() - downX, e.getY() - downY)
              > ViewConfiguration.get(view.getContext()).getScaledTouchSlop()) {
        int offset = view.selectableOffset(e.getX(), e.getY(), true);
        if (offset >= 0 && pin != offset) {
          from = Math.min(pin, offset);
          to = Math.max(pin, offset);
          mode.invalidateContentRect();
          view.invalidate();
        }
      }
      return true;
    }
    if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL) {
      view.removeCallbacks(longPress);
      if (mode == null) return false;
      if (pin == -1 && action == MotionEvent.ACTION_UP) end();
      pin = -1;
      return true;
    }
    return mode != null;
  }

  private static float distance(Rect cursor, float x, float y) {
    return (float) Math.hypot(cursor.left - x, cursor.bottom - y);
  }

  private void begin() {
    int offset = view.selectableOffset(downX, downY, false);
    if (offset < 0) return;
    String text = view.visibleText();
    int start = view.visibleStart(), limit = start + text.length();
    if (text.isEmpty()) return;
    int index = Math.min(text.length() - 1, Math.max(0, offset - start));
    BreakIterator words = BreakIterator.getWordInstance();
    words.setText(text);
    int a = words.preceding(index + 1), b = words.following(index);
    if (a == BreakIterator.DONE || b == BreakIterator.DONE) return;
    from = start + a;
    to = Math.min(limit, start + b);
    pin = from;
    mode =
        view.startActionMode(
            new ActionMode.Callback2() {
              @Override
              public boolean onCreateActionMode(ActionMode m, Menu menu) {
                for (String action :
                    new String[] {
                      "Copy",
                      "Look up",
                      "Find in book",
                      "Highlight",
                      "Add note",
                      "Send to Library note…"
                    }) menu.add(action).setShowAsAction(MenuItem.SHOW_AS_ACTION_IF_ROOM);
                String extend = view.extendAction();
                if (extend != null)
                  menu.add(extend).setShowAsAction(MenuItem.SHOW_AS_ACTION_IF_ROOM);
                return true;
              }

              @Override
              public boolean onPrepareActionMode(ActionMode m, Menu menu) {
                return false;
              }

              @Override
              public boolean onActionItemClicked(ActionMode m, MenuItem item) {
                String action = item.getTitle().toString();
                String quote = view.selectedText(from, to);
                if ("Look up".equals(action)) {
                  Dictionary.show((android.app.Activity) view.getContext(), quote);
                  return true;
                }
                if (action.equals(view.extendAction())) view.extend(from, to);
                else if ("Send to Library note…".equals(action)) view.linkedNote(from, quote);
                else if ("Find in book".equals(action)) view.findSelection(quote);
                else if ("Copy".equals(action)) {
                  view.copy(from, to, quote);
                } else view.annotate(from, quote, "Add note".equals(action));
                m.finish();
                return true;
              }

              @Override
              public void onGetContentRect(ActionMode m, View v, Rect rect) {
                rect.set(view.cursorRect(from));
                rect.union(view.cursorRect(to));
              }

              @Override
              public void onDestroyActionMode(ActionMode m) {
                mode = null;
                view.invalidate();
              }
            },
            ActionMode.TYPE_FLOATING);
    view.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS);
    view.invalidate();
  }

  void draw(Canvas canvas, Layout layout) {
    if (mode == null) return;
    path.reset();
    layout.getSelectionPath(from, to, path);
    canvas.drawPath(path, fill);
    for (int i = 0; i < 2; i++) {
      int offset = i == 0 ? from : to;
      int line = layout.getLineForOffset(offset);
      canvas.drawCircle(
          layout.getPrimaryHorizontal(offset), layout.getLineBottom(line) - radius, radius, handle);
    }
  }
}
