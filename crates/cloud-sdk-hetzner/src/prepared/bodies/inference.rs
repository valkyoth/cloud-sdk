use crate::inference::{CreateToken, UpdateToken};

body_component!(
    CreateToken<'_>,
    "create_inference_token",
    CreateToken::write_json,
    public
);
body_component!(
    UpdateToken<'_>,
    "update_inference_token",
    UpdateToken::write_json,
    public
);
