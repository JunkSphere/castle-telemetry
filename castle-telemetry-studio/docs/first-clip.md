# Follow an off-screen actor and save a clip

A character disappears from view. Did it leave the level, or did the camera move? Use Studio to check where the character went, then save the scene so someone else can inspect it.

[Find the actor](#1-look-beyond-the-camera) · [Inspect its position](#2-follow-one-actor) · [Graph its movement](#3-check-the-movement-on-a-graph) · [Save the clip](#4-save-the-first-scene)

## Open a recording

Press **Ctrl+O** and open a Log. If you use your own run, choose one with at least two scenes and follow a character of your choice in place of A3.

For the exact example, open `examples/synthetic-scene-art-demo.cctlog` from an extracted [desktop preview](https://github.com/JunkSphere/castle-telemetry/blob/main/docs/desktop-preview.md). You can open this file in Windows Studio too. The sample uses coloured shapes so you can follow each actor without game files.

These screenshots show Studio’s **1.0.0 Linux preview**. To match the colours, open **Settings → Appearance** and choose **Contrast** under **Colours**. The sample has no recorded inputs, so **Player inputs** is hidden here.

## 1. Look beyond the camera

Pause in **Positions**. Under **Display → Guides**, tick **Camera bounds** and expand **Entity labels** to choose **Enable all**. Turn off **Gameplay only** if the labels are hidden. Zoom out or use **Fit all entities** to see who is outside the frame.

![Studio’s Positions view at tick 1. The player and enemy are inside the dotted camera frame. The ally stands to the right of it.](first-clip/camera-bounds.png)

*The dotted rectangle marks the recorded view. The ally labelled A3 is still present beyond its right edge.*

## 2. Follow one actor

Click the **A3** label. If a tick details window opens, close it with **×**. In the **Inspect** sidebar, choose **Follow ID** to keep tracking this ally even if another character takes its slot later.

![Inspect shows Follow ID selected for ally 3, with 60 of 100 HP and an x coordinate of 652.](first-clip/follow-id.png)

*At tick 1, the ally’s horizontal position is 652. Press Right once to reach tick 2 and watch x change to 654.*

## 3. Check the movement on a graph

Press **Page Down** to jump to the second scene, then press **Left** once to return to the last tick of the first scene. In **Inspect → Vitals and position**, select **Graph** beside **x**. Choose **Entire recording**.

![Graphs and custom analysis shows the ally’s x coordinate rising steadily from 652 to 1250 over 300 ticks. A vertical line marks the current tick.](first-clip/position-graph.png)

*The ally’s position increases throughout both scenes. It looks stationary relative to the camera because the camera moves with it.*

Hover over the line to read a value. Clicking the line moves playback to that tick. Close the graph and return to the first scene if you moved away.

## 4. Save the first scene

1. Press **Ctrl+E** or select **Export selection** in the top right.
2. Choose **Current scene**. To trim it, drag the handles or enter tick numbers in **Left** and **Right**.
3. Choose **Save selection…** and give the clip a new filename.

![Export selection shows the first scene highlighted, with the left endpoint at tick 1 and the right endpoint at tick 149.](first-clip/scene-selection.png)

*Both endpoints count. The saved clip contains ticks 1–149, ending one tick before the second scene starts.*

Open the clip in another tab with **Ctrl+O**. In the example you should see only the first scene. Select **A3** again and check the last tick. Its **x** value is still **948**, just as in the full recording.

For a real run, check the [sharing and privacy guidance](../../FEATURES.md#sharing-and-recovery) before sending the clip. A short selection can still contain player names and mod scripts.

[Playback controls](../../FEATURES.md#playback-and-camera) · [Actor tracking](../../FEATURES.md#actors-and-attributes) · [More export options](../../START_HERE.md#sharing)
