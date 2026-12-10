# Pip: brief for a 3D character artist

This brief can be sent to a freelance 3D character artist as-is. Technical detail comes from `PIP_ARCHITECTURE.md` §4. The app's code depends on the names below, so they must match exactly.

## 1. The product

Tidyelp is a desktop app for Windows and Mac that keeps a computer tidy, fast and safe. Pip is its companion: a small elephant who shows, with body language, what the app is really doing. For example, Pip picks up a file card with its trunk and places it into a folder once the move is confirmed. Pip is rendered in real time with three.js inside the app.

## 2. The character

- **Original.** Pip must not resemble any existing film, game, toy or brand elephant. You confirm the design is your own original work. Do not use AI-generated meshes or textures built from other people's characters.
- **Style: stylized realism.** Believable elephant anatomy and proportions, slightly enlarged head and eyes for warmth. Soft skin with fine wrinkles in the normal map, so it doesn't look plastic or flat like a cartoon. It should look premium, not childish.
- **Personality:** calm, capable, kind, a little curious. A helpful colleague, not a clown.
- **Palette:** cool blue-grey skin (around `#9aa9c6`), warm pink inner ears (around `#f2a9b8`), small ivory tusks. This continues the current stand-in (`docs/pip-preview.png`).
- **Readability:** clear silhouette and readable expressions at 160 px tall (floating window) and at 500 px (main window).
- **Age and size:** a young elephant, about knee-high in proportion. No clothing or accessories in v1.

## 3. Deliverables

1. Concept sheet: front, side and 3/4 turnaround, plus 6 expression sketches (neutral, happy, thinking, worried, alert, asking). **Review point 1.**
2. Sculpt and retopology, with a textured model in a neutral pose. **Review point 2.**
3. Rig, blendshapes and animation clips (below). **Review point 3.**
4. Final files:
   - `pip.glb` (glTF 2.0 binary) with mesh, skeleton, blendshapes, embedded textures and all clips.
   - The `.blend` source file with rig controls.
   - Texture sources at full size.
   - A short readme listing anything that differs from this brief.

## 4. Technical specs

| Item | Requirement |
|---|---|
| Format | glTF 2.0 `.glb`, Y-up, 1 unit = 1 metre, Pip about 0.9 m tall, feet on the origin facing +Z |
| Compression | **No Draco and no Meshopt.** KTX2 textures only if agreed first. |
| Triangles | 30,000 or fewer in total |
| Bones | 70 or fewer, 4 or fewer influences per vertex |
| Textures | 2048² base colour, normal, and roughness/metal (ORM). They must still look good downscaled to 1024². |
| Materials | glTF PBR metallic-roughness only, no custom shaders. At most 3 materials (skin, eyes, tusks). |
| File size | `pip.glb` 8 MB or less |
| Root motion | Off. All clips play in place. |

## 5. Rig contract (exact names)

| Group | Bones / shapes |
|---|---|
| Body | `root`, `hips`, `spine_01`, `spine_02`, `spine_03`, `chest` |
| Head | `neck`, `head`, `jaw` |
| Trunk | `trunk_01` to `trunk_08`, `trunk_tip`. Even spacing, able to curl fully and reach forward. The code drives this chain with IK. |
| Ears | `ear_L_01` to `ear_L_03`, `ear_R_01` to `ear_R_03`, moving independently |
| Eyes | `eye_L`, `eye_R` (rotation gaze, pivots at the eyeball centre) |
| Legs | `leg_FL_01` to `_03`, `leg_FR_01` to `_03`, `leg_BL_01` to `_03`, `leg_BR_01` to `_03` |
| Tail | `tail_01` to `tail_04` |
| Blendshapes | `blink_L`, `blink_R`, `squint_L`, `squint_R`, `smile`, `worry`, `surprise`, `brow_up_L`, `brow_up_R`, `brow_down_L`, `brow_down_R` |
| Speech blendshapes (release 2, quote separately) | `AA`, `EE`, `OH`, `MM`, `FV` |

## 6. Animation clips (exact names)

All clips loop cleanly unless marked one-shot. They should blend with each other, and the code layers gaze, blinking and trunk reach on top. Keep eyes and lids neutral in the clips.

| Clip | Length | Notes |
|---|---|---|
| `Idle_Breathe` | 4–6 s loop | Breathing, small ear and tail sway |
| `Idle_WeightShift` | 6–8 s loop | Shifts weight between legs |
| `Think` | 3 s loop | Head tilt, trunk tip near chin, eyes up |
| `Work_Focus` | 2 s loop | Leaning in slightly, attentive |
| `Reach` | 0.8 s one-shot | Trunk extends forward (the code adjusts the target) |
| `Grip` | 0.3 s one-shot | Trunk tip curls to hold |
| `Carry` | 1 s loop | Holding something up with the trunk while stepping |
| `Place` | 0.6 s one-shot | Lowers and releases |
| `Celebrate` | 1.5 s one-shot | Happy ear flap, trunk up. Joyful but not over the top. |
| `Alert` | 1 s one-shot then hold | Ears out, head up. Attentive, not scared. |
| `Wait_Ask` | 3 s loop | Looking at the viewer, trunk gently open: "may I?" |
| `Sad_Small` | 1.2 s one-shot | Small disappointment for a failed step, quick recovery |
| `Wave` | 1.2 s one-shot | Trunk wave hello |
| `Step_L`, `Step_R` | 0.6 s each | Single steps for small moves inside the window |

## 7. Acceptance checks (run by us)

- The file loads in the three.js glTF viewer and in Tidyelp with no extra decoders.
- Every bone, blendshape and clip name above is present exactly.
- Triangle, bone and file-size limits are met.
- No visible skinning artefacts in any clip at full trunk curl or reach.
- The character is original, and you transfer full commercial rights to Tidyelp (work for hire), including the right to modify it.

## 8. Practical notes for vijay

- Where to look: character artists on ArtStation, or a freelancer marketplace. Search for "stylized realistic creature rig glTF" or "three.js character". Ask for portfolio pieces that run in real time, not only still renders.
- Ask for a fixed quote per review point. Quote voice blendshapes separately.
- The contract should state work for hire and full IP transfer, and allow no reuse of Pip in the artist's other commercial work. Showing Pip in their portfolio can be allowed.
- The app code will be built against this rig contract with the stand-in. When `pip.glb` arrives, it goes in `public/models/`.
