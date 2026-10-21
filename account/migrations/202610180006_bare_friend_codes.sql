UPDATE accounts
SET friend_code = substring(friend_code FROM 4)
WHERE friend_code ~ '^MY-[0-9]{12}$';
