// Warnings about what is about to be downloaded, for files and videos alike.

export function CannotPause() {
  return (
    <p className="mt-2 first:mt-0">
      This server does not support pausing. If the download stops, it has to
      start again.
    </p>
  );
}

export function NameTaken({ name }: { name: string }) {
  return (
    <p className="mt-2 first:mt-0">
      You already have {name} in this folder, so this one gets a number.
    </p>
  );
}
