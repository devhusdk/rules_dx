import { getCollection } from "astro:content";

export const posts = () => getCollection("posts");
