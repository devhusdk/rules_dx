import { getImage } from "astro:assets";
import { getCollection } from "astro:content";

export const pages = import.meta.glob("./*.md");
export const posts = () => getCollection("posts");
export const cover = () => getImage({ src: "/cover.png" });
export const site: string = import.meta.env.SITE;
