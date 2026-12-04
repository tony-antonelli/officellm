diesel::table! {
    kv (key) {
        key -> Text,
        value -> Text,
    }
}

diesel::table! {
    account (slot) {
        slot -> Integer,
        user_id -> Text,
        name -> Text,
        email -> Nullable<Text>,
        avatar_url -> Nullable<Text>,
        provider -> Text,
        token -> Text,
        expires_at -> BigInt,
        updated_at -> BigInt,
    }
}

diesel::table! {
    agents (id) {
        id -> Text,
        name -> Text,
        description -> Text,
        runtime -> Nullable<Text>,
        instructions -> Text,
        skills -> Text,
        created_at -> BigInt,
        updated_at -> BigInt,
    }
}

diesel::table! {
    agent_sessions (id) {
        id -> Text,
        project -> Text,
        conversation -> Text,
        agent_id -> Text,
        runtime -> Text,
        host -> Text,
        runtime_session -> Text,
        status -> Text,
        created_at -> BigInt,
        updated_at -> BigInt,
    }
}

diesel::allow_tables_to_appear_in_same_query!(kv, account, agents, agent_sessions);
