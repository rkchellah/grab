// By the host itself, so that youtube.com.evil.test does not pass.
export const isYouTubeHost = (host: string): boolean =>
  host === "youtube.com" ||
  host.endsWith(".youtube.com") ||
  host === "youtu.be";
