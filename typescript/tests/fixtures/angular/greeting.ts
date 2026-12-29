import { Component, input } from "@angular/core";

@Component({
	selector: "dx-greeting",
	templateUrl: "./greeting.html",
	styleUrl: "./greeting.css",
})
export class Greeting {
	readonly who = input("nobody");
}
