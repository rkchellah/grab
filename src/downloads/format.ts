const KB = 1024;
const MB = KB * 1024;
const GB = MB * 1024;

export function formatSize(bytes: number): string {
  if (bytes >= GB) return `${(bytes / GB).toFixed(1)} GB`;
  if (bytes > 0 && bytes < MB)
    return `${Math.max(1, Math.round(bytes / KB))} KB`;
  const mb = bytes / MB;
  return `${mb < 100 && mb % 1 ? mb.toFixed(1) : Math.round(mb)} MB`;
}

export function formatSpeed(bytesPerSecond: number): string {
  if (bytesPerSecond < MB) return `${Math.round(bytesPerSecond / KB)} KB/s`;
  return `${(bytesPerSecond / MB).toFixed(1)} MB/s`;
}

export function formatTimeLeft(seconds: number): string {
  if (seconds < 60) return "under 1 min left";
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `${minutes} min left`;
  return `${Math.floor(minutes / 60)} h ${minutes % 60} min left`;
}

export function formatFinished(finishedAt: number, now = new Date()): string {
  const date = new Date(finishedAt);
  const time = date.toLocaleTimeString([], {
    hour: "numeric",
    minute: "2-digit",
  });
  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);
  if (date.toDateString() === now.toDateString()) return `Today, ${time}`;
  if (date.toDateString() === yesterday.toDateString())
    return `Yesterday, ${time}`;
  const day = date.toLocaleDateString([], {
    day: "numeric",
    month: "short",
    year: "numeric",
  });
  return `${day}, ${time}`;
}

/** How long a video is: 3:10 or 1:02:03. */
export function formatLength(seconds: number): string {
  const whole = Math.round(seconds);
  const two = (n: number) => String(n).padStart(2, "0");
  const hours = Math.floor(whole / 3600);
  const minutes = Math.floor(whole / 60) % 60;
  return hours
    ? `${hours}:${two(minutes)}:${two(whole % 60)}`
    : `${minutes}:${two(whole % 60)}`;
}
