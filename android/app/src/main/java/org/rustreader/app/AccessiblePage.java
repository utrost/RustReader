package org.rustreader.app;

import android.graphics.Rect;
import android.os.Build;
import android.os.Bundle;
import android.view.MotionEvent;
import android.view.View;
import android.view.accessibility.*;
import java.util.ArrayList;

/** Virtual children follow the visible text in reading order on the drawn EPUB page. */
final class AccessiblePage extends AccessibilityNodeProvider {
  private static final int NONE = Integer.MIN_VALUE;
  private final ReadingPage host;
  private final AccessibilityManager manager;
  private final ArrayList<Part> parts = new ArrayList<>();
  private int focused = NONE, hovered = NONE;
  private boolean dirty = true;

  static final class Part {
    final int end;
    final String label;
    final Rect bounds;
    final boolean heading;
    final Runnable follow;

    Part(int end, String label, Rect bounds, boolean heading, Runnable follow) {
      this.end = end;
      this.label = label;
      this.bounds = bounds;
      this.heading = heading;
      this.follow = follow;
    }
  }

  AccessiblePage(ReadingPage host) {
    this.host = host;
    manager = host.getContext().getSystemService(AccessibilityManager.class);
  }

  boolean active() {
    return manager.isTouchExplorationEnabled();
  }

  void changed() {
    if (focused != NONE) send(focused, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED);
    focused = hovered = NONE;
    dirty = true;
    if (active()) host.sendAccessibilityEvent(AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED);
  }

  private void update() {
    if (dirty) {
      parts.clear();
      host.accessibleParts(parts);
      dirty = false;
    }
  }

  @Override
  public AccessibilityNodeInfo createAccessibilityNodeInfo(int id) {
    update();
    if (id == View.NO_ID) {
      AccessibilityNodeInfo node = AccessibilityNodeInfo.obtain(host);
      host.onInitializeAccessibilityNodeInfo(node);
      if (!parts.isEmpty()) {
        node.setContentDescription(null);
        node.setClickable(false);
        node.removeAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_CLICK);
      }
      for (int i = 0; i < parts.size(); i++) node.addChild(host, i);
      return node;
    }
    if (id < 0 || id >= parts.size()) return null;
    Part part = parts.get(id);
    AccessibilityNodeInfo node = AccessibilityNodeInfo.obtain();
    node.setSource(host, id);
    node.setParent(host);
    node.setPackageName(host.getContext().getPackageName());
    node.setClassName(part.follow == null ? "android.widget.TextView" : "android.widget.Button");
    node.setText(part.label);
    node.setEnabled(true);
    node.setFocusable(true);
    node.setAccessibilityFocused(focused == id);
    node.addAction(
        focused == id
            ? AccessibilityNodeInfo.ACTION_CLEAR_ACCESSIBILITY_FOCUS
            : AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS);
    if (Build.VERSION.SDK_INT >= 28) node.setHeading(part.heading);
    else if (part.heading) node.setContentDescription("Heading, " + part.label);
    if (part.follow != null) {
      node.setClickable(true);
      node.addAction(
          new AccessibilityNodeInfo.AccessibilityAction(
              AccessibilityNodeInfo.ACTION_CLICK, "Follow link"));
    }
    node.setBoundsInParent(part.bounds);
    Rect screen = new Rect(part.bounds);
    int[] origin = new int[2];
    host.getLocationOnScreen(origin);
    screen.offset(origin[0], origin[1]);
    node.setBoundsInScreen(screen);
    node.setVisibleToUser(host.isShown());
    return node;
  }

  @Override
  public AccessibilityNodeInfo findFocus(int type) {
    return type == AccessibilityNodeInfo.FOCUS_ACCESSIBILITY && focused != NONE
        ? createAccessibilityNodeInfo(focused)
        : null;
  }

  @Override
  public boolean performAction(int id, int action, Bundle args) {
    if (id == View.NO_ID) return host.performAccessibilityAction(action, args);
    update();
    if (id < 0 || id >= parts.size()) return false;
    if (action == AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS && focused != id) {
      if (focused != NONE) send(focused, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED);
      focused = id;
      send(id, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUSED);
    } else if (action == AccessibilityNodeInfo.ACTION_CLEAR_ACCESSIBILITY_FOCUS && focused == id) {
      focused = NONE;
      send(id, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED);
    } else if (action == AccessibilityNodeInfo.ACTION_CLICK && parts.get(id).follow != null) {
      parts.get(id).follow.run();
    } else return false;
    return true;
  }

  void focusPassage(int offset) {
    if (!active()) return;
    update();
    for (int i = 0; i < parts.size(); i++) {
      if (parts.get(i).end > offset) {
        performAction(i, AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, null);
        return;
      }
    }
  }

  boolean hover(MotionEvent event) {
    if (!active()) return false;
    update();
    int next = NONE;
    if (event.getActionMasked() != MotionEvent.ACTION_HOVER_EXIT) {
      for (int i = 0; i < parts.size(); i++)
        if (parts.get(i).bounds.contains((int) event.getX(), (int) event.getY())) {
          next = i;
          break;
        }
    }
    if (next == hovered) return next != NONE;
    if (next != NONE) send(next, AccessibilityEvent.TYPE_VIEW_HOVER_ENTER);
    if (hovered != NONE) send(hovered, AccessibilityEvent.TYPE_VIEW_HOVER_EXIT);
    hovered = next;
    return true;
  }

  private void send(int id, int type) {
    if (!manager.isEnabled() || host.getParent() == null) return;
    AccessibilityEvent event = AccessibilityEvent.obtain(type);
    event.setSource(host, id);
    event.setPackageName(host.getContext().getPackageName());
    if (id >= 0 && id < parts.size()) event.getText().add(parts.get(id).label);
    host.getParent().requestSendAccessibilityEvent(host, event);
  }
}
