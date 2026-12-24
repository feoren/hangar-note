//! Public RSA test keys and signatures for the signature check in `hello.rs`, made with OpenSSL only
//! for these tests. The private keys were thrown away; nothing real was ever signed with them.
//! Everything is base64; the keys are X.509 `SubjectPublicKeyInfo`, as Windows Hello gives them.

pub const MESSAGE: &[u8] = b"hangar-note test vector, not a real note";

/// 2048 bits.
pub const TEST_KEY_A: &str = "\
    MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEA6Xh9Tnhdmd0WETrNKGT9cqSF3Y0m5AY9JByfBUBUnowG\
    /zjU7gHdU59RUFYCuhg62YOT9d7RGH2bUXujFQQ51Z2nSmBpz0PwMO9xnQfEv8RJm0cW5ZsA3OggTDMg1kVBmpuB\
    BylkpXTCp3yztVTQuBkmaeZdAeGJmocR3da1cRriBqifDEsonQ52MLIE+kT2QmouYn7Ghmdx1ITDPJ0an6tfpXEc\
    CjXwP/1vQBIoAk5y6krpPB3/7sC5hnGQ1ky4neXHRKgVXPFP4/6xAaIww5f+G1WAHiDHci7Md7WII85O2yUR+pNq\
    7vAmeqCwJ5JOdTVcP1Io03KJmK/02+CvkQIDAQAB";

/// Key A over `MESSAGE`, RSASSA-PKCS1-v1_5 with SHA-256: the only right one.
pub const A_PKCS1_SHA256: &str = "\
    y1MGvuIjSr/K9ly0uzjUNjTMQAfh1yhWIFNJeUchdv7Dm60xf2MQOGKhAslA9gnbj4zP5a1jwRch6NLKIIvX/cLg\
    CBtQ77WcTK5RqphWlm/jWUnG1sgY1gr8YnpqBA9aSK9hI4Rr/PDDicps1ulqfRfkj+EyryQK/FTx5k9413U2Fes5\
    WZprZa7VO34vOpLr283mbkMCV5UaKWMuDHdzy2yLljWALjCQlGgXG4GFmOhmYoksE1WGu8DBHroUZgLh/+BGhOXq\
    7YwwS5N9IDdHVekPpAnX4Rp12GVO5Y55nDzCSlH1rWfpPeyb/ihHsFUF2HFwM+VDyrzZcu+akPi3Aw==";

/// Key A over `MESSAGE`, RSASSA-PSS with SHA-256 and a salt of 32 bytes; OpenSSL verifies it.
pub const A_PSS_SHA256: &str = "\
    wkZEh5CpebL0zwc1ZZ/lYLUcfeFslf4k8TydEqQdRi9TqudJywsog9bzgBq+LXAnd364GyNpiFCQJEaSaOIuNE6L\
    moGQhVTnZj0CMqxWeUe2VfOqAKvqIm880DmhbyvuZHfzkgf0hEalHMnbGPegkWeENue3Dc5uXhiZnzEtLHd8UTex\
    FltRcutfuVk3vaq8hVbIs0AdV0YWYbsfGuaz/os6oDIN40kmr4WIXcruXqEdeAGx5C9HxviCJSeCsyAUTqnBJ7l1\
    wCjWX4xZpjOyYl5SQNt58NMDmmoxh5+FDJav7v3ZePkJVmUuUPq4EBs8OY2LQGdSGJWRWOPQYahdYw==";

/// Key A over `MESSAGE`, RSASSA-PKCS1-v1_5 with SHA-512.
pub const A_PKCS1_SHA512: &str = "\
    lCcfWj18vhe2YCsYl0fdXl9v23aBqb6JZvm+Sa5Bmw8zHukwrMDcy2eVxkBhMVg9zCJol+t6sUyYPePF71zkZ0Vs\
    dspt8hZ+a+6M03oAsOHf2u59LYMNDyu3wYIY4RMK12Gj1IemmduN2qtgsdUPSwZ2J4jJM+bRdxOB1wWrGz8vJ4F6\
    uHhO1Sbvx6YyRVU0ZLCXlj4n3rdR6HqcVnjFx91nJY0z3PGGPF+ZTgoRSOFuC3GB34Y/IE1+dhwyafe1caFltLbn\
    nDEfs0abeGQQlHRSSbi3UkZ55El5MFL17tcVh6+nE5jcMV7gjgKx0sEX+VIriif+hTmFiCEnRcZYXA==";

/// 2048 bits, another key.
pub const TEST_KEY_B: &str = "\
    MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAnUsj1xD+QvZAg29cQ6fac7xpjRTD2gymmsqnan2sfj/f\
    TqOtIZ3/fF2pnIPTllyiqqDDw0PVR1aRewolmNGT8fDeFD25O4csHhlOQZXWtYYz3rEynfozm9Um3uHZMehmAWb3\
    Uqb60egYyJJEh8Zg5mhSSUc7034Pq/iK3YRO85Ft/W9Cf4B9vQmNc55tFu+NMqVcV/eAxvmEDnvjHchIDSpBmZ1Q\
    lCQ0OE0E5tW2C/PFU8LTYMyY9/FTY7odi7Vc8KkOBdO01BRwDORoFPLmBo6iLarZi4MAbETdbPTsYmDQeOstFrfX\
    59GcHNcVoGU1OpcB2uwCbkr3ZJ/0k0NO3wIDAQAB";

/// 1024 bits, too short.
pub const TEST_KEY_SHORT: &str = "\
    MIGfMA0GCSqGSIb3DQEBAQUAA4GNADCBiQKBgQDLJK8LQzN0IN97fELr+3IY1/qoNm+Fy7O9Ph19aENE3nAg3o8G\
    xiB7c6M5j/LfL55BL4crm7U+GiOQ+fmy2kNNporRrNht1qX0TB0hrriQC/ICfuxlWAGsxBUPSh/yEp5SuXa0BwV/\
    /qM1HgUV0ZfweJ49MwMhARrIjIkL2oTxVQIDAQAB";

/// The short key over `MESSAGE`, RSASSA-PKCS1-v1_5 with SHA-256.
pub const SHORT_PKCS1_SHA256: &str = "\
    jTERfpeBVY0WnB90mcM8Wy4Dn3cKim+VQHQiVwcDdUr5h0iIMCIXS/tl3LVf5E19z6hRRpIrVaC7J/K5czSooKay\
    gJ5broulFc3wQ7TCkLPYi7P1iTpCA4NvboFeQp2DAVpY4yAM+v9e6X3wGdBQiUPLdD4isYuaSjv/zWfv+qk=";
