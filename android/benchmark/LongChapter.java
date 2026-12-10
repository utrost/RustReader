package org.rustreader.app;

import android.content.Context;
import java.util.ArrayList;
import java.util.Arrays;
import org.json.JSONArray;
import org.json.JSONObject;

// Exercise the actual reading view with identical figure offsets on both sides
// of layout boundaries. Bookmarks and search selections use chapter-wide UTF-16.
final class LongChapter implements ReadingPage.Listener {
  private final java.util.Set<Integer> displayed = new java.util.HashSet<>();

  public void inlineIllustration(int index) {
    displayed.add(index);
  }

  public void turn(boolean forward) {}

  public void pageChanged(int number, int total) {}

  public void illustrationChanged(int index) {}

  public void toggleControls() {}

  public void reportFullyDrawn() {}

  public void follow(ChapterText.Link link) {}

  static void check(Context context) throws Exception {
    StringBuilder prose = new StringBuilder();
    for (int i = 0; i < 1450; i++) {
      if (i > 0) prose.append("\n\n");
      prose
          .append(i)
          .append(
              ". Über den Fluß 🌳. Am Ufer stehen Bäume. Across the river, boats return at dusk.");
    }
    String text = prose.toString();
    JSONArray headings = new JSONArray();
    for (int i = 100; i < 1200; i += 110) {
      int start = text.indexOf(i + ". Über");
      headings.put(start).put(start + 24);
    }
    JSONObject info =
        new JSONObject()
            .put("headings", headings)
            .put("figures", new JSONArray())
            .put("imageOnly", false)
            .put("spans", new JSONArray())
            .put("links", new JSONArray());
    ChapterText initial = new ChapterText(text, info);
    if (initial.blocks.length < 4)
      throw new AssertionError("Fixture did not cross enough layout boundaries");
    JSONArray figures = info.getJSONArray("figures");
    for (int base : initial.blocks) {
      if (base > 0) figures.put(new JSONArray().put(base - 2).put("previous"));
      figures.put(new JSONArray().put(base).put("first"));
      figures.put(new JSONArray().put(base).put("second"));
    }
    figures.put(new JSONArray().put(text.length()).put("final"));
    ChapterText chapter = new ChapterText(text, info);
    LongChapter listener = new LongChapter();
    ReadingPage page = new ReadingPage(context, listener);
    page.layout(0, 0, 1400, 1872);
    page.show(chapter, 0, -1, 1, 21);
    ArrayList<int[]> visits = new ArrayList<>();
    int offset = 0;
    do {
      int start = page.anchor(), image = page.figure();
      visits.add(new int[] {start, image});
      if (visits.size() > 2000) throw new AssertionError("Page sequence did not terminate");
      String actual = page.getContentDescription().toString();
      if (start != offset || !text.startsWith(actual, offset))
        throw new AssertionError("Gap or duplicate at UTF-16 offset " + offset);
      offset += actual.length();
    } while (page.step(true));
    if (offset != text.length() || listener.displayed.size() != figures.length())
      throw new AssertionError("Missing end of chapter");
    for (int i = visits.size() - 2; i >= 0; i--) {
      if (!page.step(false)
          || !Arrays.equals(new int[] {page.anchor(), page.figure()}, visits.get(i)))
        throw new AssertionError("Reverse page order differs at " + i);
    }
    if (page.step(false)) throw new AssertionError("Turned before first item");
    for (int i = 0; i < visits.size(); i += 7) {
      int[] mark = visits.get(i);
      int start = mark[1] >= 0 ? mark[0] : Math.min(text.length(), mark[0] + 1);
      page.show(chapter, start, mark[1], 0, 24);
      page.layout(0, 0, 1100, 1450);
      if (page.anchor() != start || page.figure() != mark[1])
        throw new AssertionError("Reflow moved chapter-wide location");
    }
  }

  @Override
  public void copy(int start, int end, String quote) {}

  @Override
  public void annotate(int offset, String quote, boolean note) {}

  @Override
  public void linkedNote(int offset, String quote) {}

  private LongChapter() {}
}
