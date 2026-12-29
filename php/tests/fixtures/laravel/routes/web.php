<?php

declare(strict_types=1);

use Illuminate\Support\Facades\Log;
use Illuminate\Support\Facades\Route;
use Illuminate\Support\Facades\Storage;

Route::get("/", function () {
    Log::info("home");
    Storage::disk("local")->put("seen.txt", "home");

    return view("home");
});
