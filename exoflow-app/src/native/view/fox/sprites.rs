//! Two original companions drawn on the same integer grid as Kitsu.
use super::*;

impl Grid {
    pub(super) fn companion(which: usize, pose: Pose) -> Self {
        if which == 0 {
            return Self::draw(pose);
        }
        let mut g = Self([CLEAR; SIDE * SIDE]);
        let owl = which == 2;
        let blink = matches!(pose.face, Face::Blink | Face::Happy);
        let dy = pose.ear;
        let shift = pose.tail;
        // Mirroring the bunny's long ears or the owl's feather tufts gives
        // the silhouettes different negative space above their faces.
        for side in [-1, 1] {
            let x = |dx| 32 + side * dx;
            if owl {
                g.poly(
                    INK,
                    &[
                        (x(4), 19),
                        (x(13), 14),
                        (x(24), 6 + dy),
                        (x(24), 22),
                        (x(29), 29),
                        (x(29), 44),
                        (x(21), 56),
                        (x(8), 61),
                    ],
                );
                g.poly(
                    TRIM,
                    &[
                        (x(3), 20),
                        (x(16), 15),
                        (x(22), 11 + dy),
                        (x(22), 23),
                        (x(26), 30),
                        (x(26), 43),
                        (x(18), 55),
                        (x(5), 57),
                    ],
                );
            } else {
                g.poly(
                    INK,
                    &[
                        (x(1), 26),
                        (x(5), 7),
                        (x(11), 1),
                        (x(17), 1),
                        (x(21 + dy), 7),
                        (x(20 + dy), 16),
                        (x(15), 32),
                    ],
                );
                g.poly(
                    FUR,
                    &[
                        (x(3), 26),
                        (x(7), 8),
                        (x(12), 3),
                        (x(16), 3),
                        (x(19 + dy), 8),
                        (x(18 + dy), 16),
                        (x(13), 31),
                    ],
                );
                g.poly(
                    SHADE,
                    &[
                        (x(5), 25),
                        (x(9), 11),
                        (x(13), 6),
                        (x(16 + dy), 9),
                        (x(12), 23),
                    ],
                );
            }
        }
        g.poly(
            INK,
            &[
                (9, 36),
                (12, 25),
                (24, 17),
                (40, 17),
                (52, 25),
                (55, 36),
                (52, 46),
                (52, 56),
                (46, 61),
                (18, 61),
                (12, 56),
                (12, 46),
            ],
        );
        g.poly(
            if owl { TRIM } else { TINT },
            &[
                (11, 36),
                (14, 26),
                (24, 19),
                (40, 19),
                (50, 26),
                (53, 36),
                (50, 46),
                (50, 55),
                (45, 59),
                (19, 59),
                (14, 55),
                (14, 46),
            ],
        );
        if !owl {
            g.poly(
                FUR,
                &[
                    (10, 35),
                    (15, 26),
                    (24, 21),
                    (39, 21),
                    (51, 28),
                    (52, 36),
                    (48, 43),
                    (40, 47),
                    (26, 48),
                    (13, 42),
                ],
            );
        }
        g.poly(
            FUR,
            &[
                (18, 57),
                (23, 47),
                (32, 44),
                (41, 47),
                (46, 57),
                (40, 59),
                (23, 59),
            ],
        );
        for side in [-1, 1] {
            let eye = 32 + side * 10;
            if owl {
                g.poly(
                    FUR,
                    &[
                        (eye - 11, 32),
                        (eye - 9, 27),
                        (eye - 5, 24),
                        (eye + 6, 24),
                        (eye + 11, 30),
                        (eye + 11, 36),
                        (eye + 5, 42),
                        (eye - 6, 42),
                        (eye - 11, 37),
                    ],
                );
            }
            let x = eye + pose.glance;
            if blink || pose.face == Face::Wink && side == 1 {
                g.rect(INK, x - 4, 33, 8, 2);
                if pose.face != Face::Blink {
                    g.rect(INK, x - 2, 31, 4, 2);
                }
            } else {
                let w = if owl { 4 } else { 3 };
                g.rect(INK, x - w, 30, 2 * w, 7);
                g.rect(INK, x - w + 1, 29, 2 * w - 2, 9);
                g.rect(LIGHT, x - w + 1, 30, 2, 3);
                if owl {
                    g.rect(SHADE, x + 1, 35, 2, 2);
                }
            }
            g.rect(SHADE, eye + side * 5 - 3, 39, 6, 2);
            let x = |dx| 32 + side * dx;
            let tip = 48 + shift;
            g.poly(
                INK,
                &[
                    (x(20), 40),
                    (x(28), tip),
                    (x(26), 56),
                    (x(17), 51),
                    (x(14), 46),
                ],
            );
            g.poly(
                if owl { CLOTH } else { TINT },
                &[
                    (x(20), 42),
                    (x(26), tip),
                    (x(25), 53),
                    (x(18), 49),
                    (x(16), 46),
                ],
            );
            g.rect(INK, eye - 6, 56, 12, 6);
            g.rect(INK, eye - 4, 62, 8, 1);
            g.rect(if owl { TRIM } else { FUR }, eye - 4, 57, 8, 4);
            g.rect(SHADE, eye, 59, 1, 2);
        }
        if owl {
            g.poly(INK, &[(28, 38), (32, 36), (36, 38), (32, 44)]);
            g.rect(SHADE, 31, 38, 2, 3);
            for (x, y) in [(25, 49), (31, 52), (37, 49)] {
                g.rect(TRIM, x - 1, y, 5, 1);
                g.rect(TRIM, x, y + 1, 3, 1);
            }
        } else {
            g.poly(INK, &[(28, 37), (36, 37), (32, 41)]);
            g.rect(INK, 31, 39, 2, 3);
            g.rect(INK, 28, 42, 8, 1);
            g.rect(TRIM, 16, 45, 32, 4);
            g.poly(INK, &[(18, 47), (25, 45), (24, 54), (15, 57)]);
            g.poly(TRIM, &[(19, 48), (24, 46), (23, 53), (17, 55)]);
            g.rect(LIGHT, 25, 46, 9, 1);
        }
        g
    }
}
