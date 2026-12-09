package org.rustreader.app;

import android.app.Activity;
import android.view.Gravity;
import android.view.View;
import android.widget.Button;
import android.widget.LinearLayout;
import java.util.function.IntConsumer;

/** On-page controls use the same search cursor as Find and the F3 shortcuts. */
final class MatchNavigation extends LinearLayout {
  private final Button results;

  MatchNavigation(Activity activity, IntConsumer step) {
    super(activity);
    setGravity(Gravity.CENTER);
    Button previous = ReadingWindow.control(activity, "‹", () -> step.accept(-1));
    previous.setContentDescription("Previous match");
    addView(previous);
    results = ReadingWindow.control(activity, "Results", () -> step.accept(0));
    addView(results);
    Button next = ReadingWindow.control(activity, "›", () -> step.accept(1));
    next.setContentDescription("Next match");
    addView(next);
    Button close = ReadingWindow.control(activity, "×", this::hide);
    close.setContentDescription("Close match navigation");
    addView(close);
    hide();
  }

  void showMatch(String count) {
    results.setText(count);
    results.setContentDescription("Show search results, " + count);
    setVisibility(View.VISIBLE);
  }

  void hide() {
    setVisibility(View.GONE);
  }
}
