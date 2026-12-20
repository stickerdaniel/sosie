import type { ClientInit } from "@sveltejs/kit/hooks";
import type { Component } from "svelte";
import type { Slot, Theme } from "../../../plugins/slots.ts";

export type HeroProps = { renders: Slot; alt: Record<Theme, string>; hero: { url: string; path: string } };

export type Variant = { Hero: Component<HeroProps>; Account: Component | undefined; Status: Component | undefined; init: ClientInit; enabled: boolean };
