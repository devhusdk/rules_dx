import { TestBed } from "@angular/core/testing";
import { Greeting } from "./greeting";

describe("Greeting", () => {
	it("renders its template and styles with a signal input", async () => {
		const fixture = TestBed.createComponent(Greeting);
		fixture.componentRef.setInput("who", "Bazel");
		await fixture.whenStable();
		const paragraph = (fixture.nativeElement as HTMLElement).querySelector("p");
		expect(paragraph?.textContent).toBe("Hello, Bazel");
		expect(getComputedStyle(paragraph as Element).color).toBe("rgb(0, 128, 0)");
	});
});
