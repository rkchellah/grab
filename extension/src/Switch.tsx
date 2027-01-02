export function Switch({
  name,
  what,
  on,
  onChange,
}: {
  name: string;
  what: string;
  on: boolean;
  onChange(wanted: boolean): void;
}) {
  return (
    <label className="flex cursor-pointer items-center gap-3 border-line border-t px-4 py-2.5">
      <span className="flex-1">
        {name}
        <small className="block text-[13px] text-soft">{what}</small>
      </span>
      <input
        type="checkbox"
        role="switch"
        aria-checked={on}
        aria-label={name}
        className="switch"
        checked={on}
        onChange={(event) => onChange(event.target.checked)}
      />
    </label>
  );
}
