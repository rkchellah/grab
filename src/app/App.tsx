import { ChromeLink } from "../browser";
import { DownloadsScreen } from "../downloads";
import "./styles.css";

export function App() {
  return <DownloadsScreen corner={<ChromeLink />} />;
}
