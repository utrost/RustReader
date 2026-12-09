package org.rustreader.app;

import android.app.Activity;
import android.speech.tts.TextToSpeech;
import android.speech.tts.UtteranceProgressListener;
import android.speech.tts.Voice;
import android.widget.Toast;
import java.text.BreakIterator;
import java.util.Locale;
import java.util.Set;

/** One offline utterance at a time. All reader state is accessed on the activity thread. */
final class EpubNarration {
  interface Listener {
    void sentence(int offset);

    void nextChapter();
  }

  private final Activity activity;
  private final Listener listener;
  private TextToSpeech engine;
  private BreakIterator sentences;
  private String text, pending;
  private int generation, serial, at, sentenceStart, end;
  private boolean ready;

  EpubNarration(Activity activity, Listener listener) {
    this.activity = activity;
    this.listener = listener;
  }

  boolean active() {
    return engine != null;
  }

  void pause() {
    generation++;
    ready = false;
    pending = text = null;
    sentences = null;
    if (engine != null) {
      engine.stop();
      engine.shutdown();
      engine = null;
    }
  }

  private void failed(String message) {
    pause();
    Toast.makeText(activity, message, Toast.LENGTH_LONG).show();
  }

  void start(Locale language) {
    pause();
    final int session = generation;
    engine =
        new TextToSpeech(
            activity,
            status ->
                activity.runOnUiThread(
                    () -> {
                      if (session != generation) return;
                      if (status != TextToSpeech.SUCCESS || engine == null) {
                        failed("Could not start the device speech engine");
                        return;
                      }
                      Voice voice = localVoice(language);
                      if (voice == null || engine.setVoice(voice) != TextToSpeech.SUCCESS) {
                        failed(
                            "Install an offline voice for "
                                + language.getDisplayLanguage()
                                + " in device speech settings");
                        return;
                      }
                      engine.setOnUtteranceProgressListener(
                          new UtteranceProgressListener() {
                            public void onStart(String id) {}

                            public void onError(String id) {
                              activity.runOnUiThread(
                                  () -> {
                                    if (id.equals(pending))
                                      failed(
                                          "The offline speech engine could not read this sentence");
                                  });
                            }

                            public void onDone(String id) {
                              activity.runOnUiThread(
                                  () -> {
                                    if (!id.equals(pending)) return;
                                    at = end;
                                    speak();
                                  });
                            }
                          });
                      ready = true;
                      speak();
                    }));
  }

  private Voice localVoice(Locale language) {
    Set<Voice> voices = engine.getVoices();
    Voice best = null;
    int score = -1;
    if (voices != null)
      for (Voice voice : voices) {
        if (voice.isNetworkConnectionRequired()
            || !language.getLanguage().equals(voice.getLocale().getLanguage())) continue;
        Set<String> features = voice.getFeatures();
        if (features != null && features.contains(TextToSpeech.Engine.KEY_FEATURE_NOT_INSTALLED))
          continue;
        int rank = (voice.getLocale().equals(language) ? 1000 : 0) + voice.getQuality();
        if (rank > score) {
          best = voice;
          score = rank;
        }
      }
    return best;
  }

  void chapter(String body, Locale language, int offset) {
    if (!active()) return;
    text = body;
    sentences = BreakIterator.getSentenceInstance(language);
    sentences.setText(text);
    at = Math.max(0, Math.min(offset, text.length()));
    if (at < text.length() && !sentences.isBoundary(at)) at = sentences.preceding(at);
    speak();
  }

  private void speak() {
    if (!ready || text == null) return;
    while (at < text.length() && Character.isWhitespace(text.charAt(at))) at++;
    if (at == text.length()) {
      pending = text = null;
      listener.nextChapter();
      return;
    }
    int boundary = sentences.following(at);
    sentenceStart = sentences.preceding(boundary);
    end = Math.min(boundary, at + TextToSpeech.getMaxSpeechInputLength());
    if (end < text.length() && Character.isHighSurrogate(text.charAt(end - 1))) end--;
    listener.sentence(sentenceStart);
    pending = generation + "-" + (++serial);
    if (engine.speak(text.substring(at, end), TextToSpeech.QUEUE_FLUSH, null, pending)
        == TextToSpeech.ERROR) failed("The offline speech engine could not start reading");
  }
}
