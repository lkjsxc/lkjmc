package com.lkjsxc.lkjmc.common;

/**
 * The one colour and symbol convention for every line a player reads in game.
 *
 * <p>Four hues only: one accent, one "done" green, one amber for waiting and warnings, one red.
 * Everything else is white or grey. Each hue sits next to a classic Minecraft colour so Bedrock
 * (which Geyser maps to the sixteen classic colours) shows the same meaning as Java.
 *
 * <p>Colour is never the only signal: waiting, warnings and errors carry a symbol, and the words
 * themselves say what happened. The symbols are plain ASCII, Latin-1 or JIS X 0208 characters, so
 * they exist in the default font of both editions and in every Japanese font.
 */
public enum Tone {
  /** Neutral information and instructions: plain text, no symbol. */
  INFO(0xF2F2F5, ""),
  /** Something worked or the player arrived. */
  SUCCESS(0x70E870, ""),
  /** Something is in progress and the player only has to wait. */
  WAIT(0xFFB84D, "…"),
  /** Something did not work but there is a clear next step. */
  WARN(0xFFB84D, "!"),
  /** The request failed. */
  ERROR(0xFF6B6B, "×");

  /** The one accent: the brand tag, menu titles and everything a player can click. */
  public static final int ACCENT_RGB = 0x5CE1E6;
  /** Colour of the brand tag in front of every chat line. */
  public static final int BRAND_RGB = ACCENT_RGB;
  /** Colour of clickable text. */
  public static final int ACTION_RGB = ACCENT_RGB;
  /** Colour of ordinary text. */
  public static final int BODY_RGB = 0xF2F2F5;
  /** Colour of secondary text such as hints and list details. */
  public static final int MUTED_RGB = 0xAAAAAA;
  /** Colour of things that are not available now. Still light enough to read on Bedrock. */
  public static final int DIM_RGB = 0x8E8E96;
  /** Brand tag used in front of chat lines. */
  public static final String BRAND = "lkjsxc.com";
  /** Between the brand tag and the text. */
  public static final String SEPARATOR = " » ";
  /** In front of the one line that says what a click does. */
  public static final String ACTION_MARK = "→ ";
  /** In front of the one line that says why a click does nothing. */
  public static final String BLOCKED_MARK = "× ";
  /** Between short facts on one line: "3人 · 1.21.4". */
  public static final String DOT = " · ";

  private final int rgb;
  private final String symbol;

  Tone(int rgb, String symbol) {
    this.rgb = rgb;
    this.symbol = symbol;
  }

  public int rgb() {
    return rgb;
  }

  public String symbol() {
    return symbol;
  }

  /** The symbol with its trailing space, or nothing for tones that have no symbol. */
  public String prefix() {
    return symbol.isEmpty() ? "" : symbol + " ";
  }
}
