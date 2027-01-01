import { Pieces } from "./Pieces";
import { mainButton } from "./styles";

const page =
  "grid h-full place-content-center justify-items-center gap-2 px-5 pt-5 pb-[60px] text-center";
const title = "font-display font-semibold text-xl";
const text = "mb-2.5 max-w-[46ch] text-soft";

export function Loading() {
  return (
    <div role="status" className={page}>
      <p className={text}>Loading your downloads...</p>
    </div>
  );
}

export function LoadError({ onRetry }: { onRetry(): void }) {
  return (
    <div role="alert" className={page}>
      <h2 className={title}>Grab could not load your downloads</h2>
      <p className={text}>
        Try again. If that does not help, close Grab and open it again.
      </p>
      <button type="button" className={mainButton} onClick={onRetry}>
        Try again
      </button>
    </div>
  );
}

export function Empty({ onAdd }: { onAdd(): void }) {
  return (
    <div className={page}>
      <div aria-hidden="true" className="mb-3.5 w-[260px]">
        <Pieces pieces={new Array<boolean>(60).fill(false)} />
      </div>
      <h2 className={title}>No downloads yet</h2>
      <p className={text}>
        Copy the link to a video, or to a file such as a ZIP or PDF, and add it
        here.
      </p>
      <button type="button" className={mainButton} onClick={onAdd}>
        Add download
      </button>
    </div>
  );
}
