import { PUBLIC_SITE_NAME } from "astro:env/client";
import { getCollection } from "astro:content";

export async function titles(): Promise<string[]> {
	const posts = await getCollection("posts");
	return posts.map((post) => `${PUBLIC_SITE_NAME}: ${post.data.title}`);
}
