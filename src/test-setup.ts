// jsdom has <dialog> but not these two methods. Real focus trapping is the
// browser's job, and is checked there. Handing focus back is copied here, so a
// dialog that closes too late fails a test.
if (typeof HTMLDialogElement !== "undefined") {
  const openers = new WeakMap<HTMLDialogElement, Element | null>();
  Object.assign(HTMLDialogElement.prototype, {
    showModal(this: HTMLDialogElement) {
      openers.set(this, document.activeElement);
      this.open = true;
    },
    close(this: HTMLDialogElement) {
      this.open = false;
      const opener = openers.get(this);
      if (this.isConnected && opener instanceof HTMLElement) opener.focus();
    },
  });
}
