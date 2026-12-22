//! src/ui/shell/services.rs: what the interface asks for, and what it is
//! told. A host's companion says these; the page says them of its film.
import type { Btn } from "./mod.ts";
import type { Ask, What } from "./share.ts";
import type { Message as Said } from "./talk.ts";

/** Feedback for something the user did, by the name of its sound. */
export type Cue = "press" | "tick" | "pickup" | "place" | "open" | "theater-enter" | "theater-exit";
export type MediaAction =
  | "previous"
  | "next"
  | "back"
  | "toggle"
  | "forward"
  | "quieter"
  | "louder";
export type CallAction = "connect" | "mute" | "deafen" | "leave";
export type Request =
  /** The theater screen's client, or none outside theater. */
  | { screen: { pid: number | null } }
  | { media: { id: number; action: MediaAction } }
  | { call: CallAction }
  /** Tell what this thread says from now on, or none. */
  | { thread: string | null }
  | { cinema: boolean }
  /** How loud the theater screen is, in percent of what its app makes it. */
  | { volume: number }
  /** Go to where one joins a lobby, leave this one, turn our microphone on or
   *  off in it, or take a seat. */
  | { lobby: "join" | "leave" | "mic" | { seat: number } }
  /** Have them choose another avatar. */
  | { avatar: "add" }
  | { shared: { id: number; what: What } }
  /** The app is shown nothing, or no longer. */
  | { unshared: number };
/** Something that plays, or lately did. */
export interface Player {
  id: number;
  /** It belongs to the window on the theater screen. */
  screen: boolean;
  playing: boolean;
  app: string;
  icon: string;
  title: string;
  artist: string;
  /** A picture file, or empty. */
  art: string;
  /** Seconds. A length of 0 is not known. */
  position: number;
  length: number;
  /** What it can do: next and previous, seeking, its own volume. */
  skips: boolean;
  seeks: boolean;
  volume: boolean;
}
export const NOTHING: Player = {
  id: 0,
  screen: false,
  playing: false,
  app: "",
  icon: "",
  title: "",
  artist: "",
  art: "",
  position: 0,
  length: 0,
  skips: false,
  seeks: false,
  volume: false,
};
/** How far getting to see an app's goings-on is. */
export type Access = "" | "closed" | "locked" | "asking" | "live";
export interface Person {
  name: string;
  /** A picture file, or empty. */
  picture: string;
  speaking: boolean;
  muted: boolean;
}
export interface Call {
  state: Access;
  name: string;
  people: Person[];
  /** The user's own microphone and ears. */
  muted: boolean;
  deafened: boolean;
}
export const QUIET: Call = { state: "", name: "", people: [], muted: false, deafened: false };
export type Status =
  | "approval"
  | "input"
  | "failed"
  | "preparing"
  | "working"
  | "waiting"
  | "woke"
  | "done";
export interface Thread {
  id: string;
  title: string;
  status: Status;
}
export interface Threads {
  state: Access;
  items: Thread[];
}
/** What the thread the user has open says. */
export interface Reading {
  id: string;
  items: Said[];
  /** Since when it has been working, in Unix time, if it is. */
  since: number | null;
}
export interface Cinema {
  active: boolean;
  /** Why it cannot run here. */
  unavailable: string | null;
}
export type Message =
  | { event: "media"; items: Partial<Player>[] }
  | ({ event: "call" } & Partial<Call>)
  | ({ event: "threads" } & Partial<Threads>)
  | ({ event: "thread" } & Reading)
  | ({ event: "cinema" } & Partial<Cinema>)
  | ({ event: "share" } & Ask)
  | { event: "unshare"; id: number };
/** A press, for whoever drives the interface from elsewhere. */
export type Press = Btn;
