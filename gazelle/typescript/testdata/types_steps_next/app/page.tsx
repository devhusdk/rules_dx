import styles from "./page.module.css";
import { title } from "@/components/title";

export default function Page() {
	return <h1 className={styles.title}>{title}</h1>;
}
