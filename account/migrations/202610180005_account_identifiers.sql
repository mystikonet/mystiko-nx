UPDATE accounts
SET friend_code = 'MY-' || friend_code
WHERE friend_code ~ '^[0-9]{12}$';

UPDATE accounts
SET nex_password = left(nex_password || replace(gen_random_uuid()::text, '-', ''), 16)
WHERE length(nex_password) <> 16;

SELECT setval(
    'account_pid_seq',
    GREATEST(
        (SELECT last_value FROM account_pid_seq),
        COALESCE((SELECT max(pid) FROM accounts), 1800000000)
    ),
    true
);
