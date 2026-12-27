---
name: globe-and-map-moves
description: A turning globe that travels from one place to another, and map moves for journeys, reach and "where in the world".
when_to_use: The story names places - a trip, a company's data centres, where viewers are from, how far something spread.
tools: assets_search, assets_import, assets_set_license, timeline_add_clip, timeline_set_speed, transition_apply, audio_add_sfx, review_render_frame
tags: globe, earth, world, map, travel, country, city, route, journey, location, flight, zoom, planet, d3, geography
---

# Globe and map moves

A globe answers "where?" in two seconds. After that it is decoration.

## Principles
- **The camera follows the line.** Turn the globe so the travelling point stays near the middle.
- **Pull back, then go in.** Zoom out a little halfway along the trip, and back in on arrival. It feels like a flight.
- **Land, sea, one line.** Leave out borders, rivers and labels the story does not use.
- **Two names at most.** The start is named first, the end when the line gets there. Give names a dark outline or a small box: white letters vanish over pale land.

## Procedure
1. Write down each place with its longitude and latitude, checked against a source.
2. Choose the way: stock footage for a mood (assets_search "earth rotating"), or drawn with code when real places matter.
3. For a drawn one, use an orthographic projection and move along the great circle between the points. The motion-graphics-with-code playbook covers rendering and importing.
4. Put it on the timeline so that the arrival lands on the spoken name.
5. Cut from the arrival straight to footage of that place, or to the speaker saying it.

## Recipes
- **Timing at 30 fps:** globe grows in over 20 frames, travels for 60, name appears 4 frames before it stops, hold 30.
- **Code, with d3-geo and world-atlas:** `const at = geoInterpolate(from, to)(t)`, then `geoOrthographic().rotate([-at[0], -at[1]]).clipAngle(90)`. Scale by `1 - 0.18 * Math.sin(Math.PI * t)` for the pull back. Draw the route as the points from 0 to `t`. Points are [longitude, latitude], in that order.
- **Behind the globe:** hide a pin once it is more than a quarter turn from the middle (`geoDistance` above 1.57).
- **Several places:** one hop each, 40 frames, and leave the earlier lines faintly visible.
- **Reach:** no travel. Turn slowly and light the places one after another, 5 frames apart.
- **Flat map:** better for one country. Push in on it, and never tilt the text.

## Checklist
- [ ] Each pin is on the right city, not in the sea: longitude and latitude were not swapped.
- [ ] The line grows out of the start and touches the end.
- [ ] Names can be read, and sit clear of the caption area.
- [ ] The map's source and license are recorded. Natural Earth data is public domain.
