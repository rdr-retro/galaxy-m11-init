package android.webkit;

public class ConsoleMessage {
    public enum MessageLevel { TIP, LOG, WARNING, ERROR, DEBUG }

    private final MessageLevel level;
    private final String message, source;
    private final int line;

    public ConsoleMessage(String message, String sourceId, int lineNumber, MessageLevel level) {
        this.message = message;
        this.source = sourceId;
        this.line = lineNumber;
        this.level = level;
    }

    public MessageLevel messageLevel() { return level; }
    public String message() { return message; }
    public String sourceId() { return source; }
    public int lineNumber() { return line; }
}
