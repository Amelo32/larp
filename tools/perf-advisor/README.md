# Performance advisor

A small window that sits beside the game and tells you which setting to change for the scene you are in. It reads larp's log as the game writes it.

Start it with `8-Perf-Advisor.bat` in the `Larp` folder, before or after the game. It needs [Python 3 for Windows](https://www.python.org/downloads/windows/), which includes the window toolkit it uses.

## No effect on the game

- It only reads the newest log in `Larp\logs`, and only the part added since the last read, every 2 seconds. The game writes those lines anyway.
- It runs at idle priority. On a test PC it used about 0.3% of one CPU core and 33 MB of RAM, with no GPU use.
- It never changes settings itself, because larp reads `settings.ini` while the game runs. Set what it suggests in F10; most changes take effect at once.

## What it shows

- **The scene:** city / driving (7,000 draws a frame or more) or on foot / quiet.
- **Numbers:**
  - game fps and the worst 5% of frames
  - GPU busy %
  - video memory used out of the budget
  - the longest frame
  - fps on screen (game fps times frame generation)
- **A graph** of the last 5 minutes of play: fps against the cap, GPU busy %, and marks for city frames.
- **Advice:**
  - **Red:** the card cannot hold the cap. Lower the setting named first; the cheapest loss in picture is listed first.
  - **Green:** there is room to spare in the city. Raise the setting named first; the biggest picture gain is listed first. For a render-size change it estimates the GPU load afterwards.
  - **Orange:** hitches, saying whether pipelines are still compiling or streaming is the cause, or video memory that is nearly full.
  - **Grey:** memory-only upgrades when video memory is free.

## How it judges

- **When it advises:**
  - Raising is advised only from the city, using the last 3 minutes of city play, because the city is the heaviest place.
  - Lowering is advised from any scene.
  - Menus, loading screens, pauses and the 10 s after a setting change are not counted. After each change in F10 it measures again from scratch.
- **Thresholds:**

  | It decides | When |
  |---|---|
  | The game holds the cap | Average fps within 0.7 of the cap, and the worst 5% within 2 |
  | The card is the limit | Below the cap with the GPU at 88% busy or more |
  | The game's own thread or streaming is the limit (graphics settings will not help much) | Below the cap with the GPU under 75% busy |
  | There is room to raise a setting | A steady cap in the city with the GPU at 80% busy or less |
  | A frame is a hitch | Longer than 1.8 times the frame interval (60 ms at 30 fps) |

- **Order of suggestions:**
  - **Lower:** sun screen-space shadows, screen-space samples, ray-traced sun shadows, lighting, reflections, frame generation, then render size last.
  - **Raise:** render size (up to 71%), ray-traced sun shadows, reflections, lighting. It also suggests a 40 fps cap when the card would stay under about 85% busy.

## A recorded session

```
python -I perf_advisor.py --replay ..\..\logs\<log file>
```

This prints the advice the session would have received, once a minute.
