import { auth } from "#lib/auth/page.ts";
import type { Notice, View } from "#lib/auth/controller.ts";
import type { ErrorFields } from "#lib/sosie/job.ts";

export const SETTINGS = "https://github.com/settings/applications";

export const NOTICE_COPY: Record<Notice, string> = {
  expired: "Your GitHub sign-in expired, sign in again.",
  cancelled: "Sign-in cancelled.",
  incomplete: "Sign-in did not complete, try again.",
  replaced: "A newer sign-in or a sign-out replaced this one.",
  busy: "Sign-in is busy in another tab, try again.",
  "unavailable-here": "Sign-in is unavailable here.",
  "unavailable-browser": "Sign-in is unavailable in this browser.",
  "no-locks": "This browser cannot keep or end the GitHub sign-in here.",
  changed: "The sign-in changed, submit again.",
};

export class Account {
  view = $state<View>({ tab: { kind: "anon" }, out: "none", notice: undefined, busy: false });
  #offerable: boolean | undefined;

  constructor() {
    auth().subscribe((view) => (this.view = view));
  }

  get returned(): boolean {
    return auth().returned;
  }

  get login(): string | undefined {
    return this.view.tab.kind === "signed-in" ? this.view.tab.login : undefined;
  }

  get canSignIn(): boolean {
    return this.view.tab.kind === "anon" && auth().supported;
  }

  offer(error: ErrorFields | undefined): boolean {
    if (error?.code !== "rate-limited" || this.view.tab.kind !== "anon") return false;
    this.#offerable ??= auth().canOffer();
    return this.#offerable;
  }

  signIn = () => auth().signIn();
  signOut = () => auth().signOut();
  retry = () => auth().retry();
}

let account: Account | undefined;

export const useAccount = (): Account => (account ??= new Account());
